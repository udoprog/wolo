use core::time::Duration;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, btree_set};
use std::io;
use std::mem;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::str::SplitAsciiWhitespace;
use std::sync::Arc;

use macaddr::MacAddr6;
use terrarium::Filesystem;
use tokio::sync::{RwLock, RwLockReadGuard};
use tokio::task;
use tokio::time;
use twox_hash::xxhash3_128;
use uuid::Uuid;

use crate::config::Config;

/// Files read by default, which are not required to exist.
const DEFAULT_PATHS: [&str; 2] = ["/etc/ethers", "/etc/hosts"];

/// Builder for the host monitoring state.
pub struct Builder {
    ether_paths: Vec<PathBuf>,
    host_paths: Vec<PathBuf>,
}

impl Builder {
    /// Add an /etc/ethers file to monitor.
    pub fn add_ethers_path(&mut self, path: &Path) {
        self.ether_paths.push(path.to_owned());
    }

    /// Add an /etc/hosts file to monitor.
    pub fn add_hosts_path(&mut self, path: &Path) {
        self.host_paths.push(path.to_owned());
    }

    /// Build the host monitoring state.
    pub fn build(self) -> State {
        let inner = Inner {
            ether_paths: self.ether_paths,
            host_paths: self.host_paths,
            hosts: RwLock::new(Vec::new()),
        };

        State {
            inner: Arc::new(inner),
        }
    }
}

struct Inner {
    ether_paths: Vec<PathBuf>,
    host_paths: Vec<PathBuf>,
    hosts: RwLock<Vec<Host>>,
}

/// Representation of a host on the network.
#[derive(Debug, Default, PartialEq)]
pub struct Host {
    pub id: Uuid,
    pub names: BTreeSet<String>,
    pub macs: BTreeSet<MacAddr6>,
    /// Addresses listed for the host in hosts files.
    pub addresses: BTreeSet<IpAddr>,
    pub preferred_name: Option<String>,
    pub ignore: bool,
}

impl Host {
    /// Get an iterator over the host names.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let (head, tail) = if let Some(preferred) = &self.preferred_name {
            (Some(preferred.as_str()), btree_set::Iter::default())
        } else {
            (None, self.names.iter())
        };

        head.into_iter().chain(tail.map(|n| n.as_str()))
    }

    pub fn build_id(&mut self) {
        const NAME: u8 = 0x01;
        const MAC: u8 = 0x02;
        const V4: u8 = 0x03;
        const V6: u8 = 0x04;

        let mut hasher = xxhash3_128::Hasher::default();

        let bytes = (self.names.len() as u64).to_be_bytes();
        hasher.write(&bytes);

        for name in &self.names {
            hasher.write(&[NAME]);
            hasher.write(name.as_bytes());
        }

        let bytes = (self.macs.len() as u64).to_be_bytes();
        hasher.write(&bytes);

        for mac in &self.macs {
            hasher.write(&[MAC]);
            hasher.write(mac.as_bytes());
        }

        let bytes = (self.addresses.len() as u64).to_be_bytes();
        hasher.write(&bytes);

        for address in &self.addresses {
            match address {
                IpAddr::V4(ip) => {
                    hasher.write(&[V4]);
                    hasher.write(&ip.octets());
                }
                IpAddr::V6(ip) => {
                    hasher.write(&[V6]);
                    hasher.write(&ip.octets());
                }
            }
        }

        self.id = Uuid::from_u128(hasher.finish_128());
    }

    /// Merge another host into this one, whose preferred name wins.
    fn merge(&mut self, other: Host) {
        self.names.extend(other.names);
        self.macs.extend(other.macs);
        self.addresses.extend(other.addresses);
        self.preferred_name = self.preferred_name.take().or(other.preferred_name);
        self.ignore |= other.ignore;
    }
}

/// State shared between the host monitoring task and the web server.
#[derive(Clone)]
pub struct State {
    inner: Arc<Inner>,
}

impl State {
    /// Get a read lock on the current list of hosts.
    pub async fn hosts(&self) -> RwLockReadGuard<'_, [Host]> {
        let hosts = self.inner.hosts.read().await;
        RwLockReadGuard::map(hosts, |v| v.as_slice())
    }
}

impl State {
    /// Create a new builder for the host monitoring state.
    pub fn builder() -> Builder {
        Builder {
            ether_paths: Vec::new(),
            host_paths: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_hosts(hosts: Vec<Host>) -> Self {
        Self {
            inner: Arc::new(Inner {
                ether_paths: Vec::new(),
                host_paths: Vec::new(),
                hosts: RwLock::new(hosts),
            }),
        }
    }
}

/// Split a file into the words of each line, without comments.
///
/// Lines which are not valid UTF-8 outside of their comment are skipped.
fn lines(bytes: &[u8]) -> impl Iterator<Item = SplitAsciiWhitespace<'_>> {
    bytes.split(|b| *b == b'\n').filter_map(|line| {
        let line = line.split(|b| *b == b'#').next()?;
        Some(str::from_utf8(line).ok()?.split_ascii_whitespace())
    })
}

/// Parse the contents of an ethers file.
fn parse_ethers(bytes: &[u8]) -> impl Iterator<Item = Host> {
    lines(bytes).filter_map(|mut words| {
        let mac = words.next()?.parse::<MacAddr6>().ok()?;
        let names = words.map(str::to_owned).collect::<BTreeSet<_>>();

        if names.is_empty() {
            return None;
        }

        Some(Host {
            names,
            macs: BTreeSet::from([mac]),
            ..Host::default()
        })
    })
}

/// Parse the contents of a hosts file.
fn parse_hosts(bytes: &[u8]) -> impl Iterator<Item = Host> {
    lines(bytes).filter_map(|mut words| {
        let ip = words.next()?.parse::<IpAddr>().ok()?;

        if ip.is_loopback() || ip.is_multicast() || ip.is_unspecified() {
            return None;
        }

        let names = words.map(str::to_owned).collect::<BTreeSet<_>>();

        if names.is_empty() {
            return None;
        }

        Some(Host {
            names,
            addresses: BTreeSet::from([ip]),
            ..Host::default()
        })
    })
}

struct Reader {
    fs: Filesystem,
    /// Paths which could not be read the last time they were tried.
    unreadable: HashSet<PathBuf>,
}

impl Reader {
    fn new(fs: Filesystem) -> Self {
        Self {
            fs,
            unreadable: HashSet::new(),
        }
    }

    /// Read the given paths in order, treating files which cannot be read as
    /// empty.
    async fn read(&mut self, paths: &Arc<[PathBuf]>) -> Vec<Vec<u8>> {
        let results = task::spawn_blocking({
            let fs = self.fs.clone();
            let paths = paths.clone();
            move || paths.iter().map(|path| fs.read(path)).collect::<Vec<_>>()
        });

        let results = match results.await {
            Ok(results) => results,
            Err(error) => {
                let error = error.to_string();
                let failed = |_| Err(io::Error::other(error.as_str()));
                paths.iter().map(failed).collect()
            }
        };

        paths
            .iter()
            .zip(results)
            .map(|(path, result)| self.contents(path, result))
            .collect()
    }

    fn contents(&mut self, path: &Path, result: io::Result<Vec<u8>>) -> Vec<u8> {
        match result {
            Ok(bytes) => {
                self.unreadable.remove(path);
                bytes
            }
            Err(error) => {
                if self.should_report(path, error.kind()) {
                    tracing::warn!("{}: Could not read file: {error}", path.display());
                }

                Vec::new()
            }
        }
    }

    /// Record that a path could not be read, returning `true` if this is news.
    fn should_report(&mut self, path: &Path, kind: io::ErrorKind) -> bool {
        if kind == io::ErrorKind::NotFound && DEFAULT_PATHS.iter().any(|p| path == Path::new(p)) {
            return false;
        }

        self.unreadable.insert(path.to_owned())
    }
}

/// Collects hosts, joining those which share a name or a MAC address.
#[derive(Default)]
struct Collector {
    hosts: BTreeMap<u64, Host>,
    by_mac: HashMap<MacAddr6, u64>,
    by_name: HashMap<String, u64>,
    next: u64,
}

impl Collector {
    fn add_from_config(&mut self, config: &Config) {
        for h in &config.hosts {
            self.add(Host {
                names: h.names.clone(),
                macs: h.macs.clone(),
                preferred_name: h.preferred_name.clone(),
                ignore: h.ignore,
                ..Host::default()
            });
        }
    }

    /// Add a host, merging it with every host it has a name or MAC address in
    /// common with.
    fn add(&mut self, mut host: Host) {
        let mut matches = BTreeSet::new();

        matches.extend(host.macs.iter().filter_map(|m| self.by_mac.get(m)).copied());
        matches.extend(
            host.names
                .iter()
                .filter_map(|n| self.by_name.get(n))
                .copied(),
        );

        for key in matches {
            if let Some(existing) = self.hosts.remove(&key) {
                host.merge(existing);
            }
        }

        let key = self.next;
        self.next = self.next.wrapping_add(1);

        for &mac in &host.macs {
            self.by_mac.insert(mac, key);
        }

        for name in &host.names {
            self.by_name.insert(name.clone(), key);
        }

        self.hosts.insert(key, host);
    }

    /// Take the collected hosts which are not ignored, ordered by their id.
    fn take(&mut self) -> Vec<Host> {
        let mut hosts = mem::take(self)
            .hosts
            .into_values()
            .filter(|h| !h.ignore)
            .collect::<Vec<_>>();

        for host in &mut hosts {
            host.build_id();
        }

        hosts.sort_by_key(|h| h.id);
        hosts
    }
}

/// Spawn the host monitoring task.
pub async fn spawn(fs: Filesystem, state: State, config: Arc<Config>) {
    let mut reader = Reader::new(fs);
    let mut collector = Collector::default();

    let Inner {
        ether_paths,
        host_paths,
        ..
    } = &*state.inner;

    let paths = ether_paths.iter().chain(host_paths).cloned();
    let paths = paths.collect::<Arc<[_]>>();

    loop {
        let files = reader.read(&paths).await;
        let mut files = files.iter();

        for bytes in files.by_ref().take(ether_paths.len()) {
            parse_ethers(bytes).for_each(|host| collector.add(host));
        }

        for bytes in files {
            parse_hosts(bytes).for_each(|host| collector.add(host));
        }

        collector.add_from_config(&config);

        let hosts = collector.take();

        let changed = {
            let existing = state.inner.hosts.read().await;
            !existing.iter().map(|h| h.id).eq(hosts.iter().map(|h| h.id))
        };

        if changed {
            tracing::info!("Updated hosts");
            *state.inner.hosts.write().await = hosts;
        }

        time::sleep(Duration::from_secs(30)).await;
    }
}

#[cfg(test)]
mod tests {
    use terrarium::Memory;

    use super::*;

    const MAC1: &str = "00:11:22:33:44:01";
    const MAC2: &str = "00:11:22:33:44:02";

    fn collect(ethers: &[u8], hosts: &[u8]) -> Vec<Host> {
        let mut collector = Collector::default();
        parse_ethers(ethers).for_each(|h| collector.add(h));
        parse_hosts(hosts).for_each(|h| collector.add(h));
        collector.take()
    }

    fn names(host: &Host) -> Vec<&str> {
        host.names.iter().map(String::as_str).collect()
    }

    fn all_names(hosts: &[Host]) -> BTreeSet<Vec<&str>> {
        hosts.iter().map(names).collect()
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn mac(s: &str) -> MacAddr6 {
        s.parse().unwrap()
    }

    #[test]
    fn words_are_separated_by_any_whitespace() {
        let hosts =
            parse_hosts(b"10.0.0.1\tone\r\n  10.0.0.2 \t two\ttwo.lan  \n").collect::<Vec<_>>();
        assert_eq!(hosts.len(), 2);
        assert_eq!(names(&hosts[0]), ["one"]);
        assert_eq!(hosts[0].addresses, BTreeSet::from([ip("10.0.0.1")]));
        assert_eq!(names(&hosts[1]), ["two", "two.lan"]);

        let ethers = parse_ethers(b"00:11:22:33:44:01\tone\n").collect::<Vec<_>>();
        assert_eq!(ethers.len(), 1);
        assert_eq!(names(&ethers[0]), ["one"]);
        assert_eq!(ethers[0].macs, BTreeSet::from([mac(MAC1)]));
    }

    #[test]
    fn comments_are_not_names() {
        let hosts =
            parse_hosts(b"# 10.0.0.1 no\n10.0.0.2 one two # trailing note\n10.0.0.3 three#x\n")
                .collect::<Vec<_>>();
        assert_eq!(hosts.len(), 2);
        assert_eq!(names(&hosts[0]), ["one", "two"]);
        assert_eq!(names(&hosts[1]), ["three"]);

        let ethers = parse_ethers(b"#00:11:22:33:44:01 no\n00:11:22:33:44:02 two # note\n")
            .collect::<Vec<_>>();
        assert_eq!(ethers.len(), 1);
        assert_eq!(names(&ethers[0]), ["two"]);
    }

    #[test]
    fn lines_without_a_usable_address_or_name_are_skipped() {
        let text =
            b"\n10.0.0.1\n10.0.0.1 # one\nbad one\n127.0.0.1 a\n::1 b\n0.0.0.0 c\nff02::1 d\n";
        assert_eq!(parse_hosts(text).count(), 0);
        assert_eq!(parse_ethers(b"\n00:11:22:33:44:01\nbad one\n").count(), 0);
    }

    #[test]
    fn invalid_utf8_only_skips_its_own_line() {
        let hosts =
            parse_hosts(b"10.0.0.1 one\n10.0.0.2 \xff\n10.0.0.3 three # \xff\n10.0.0.4 four")
                .collect::<Vec<_>>();
        assert_eq!(
            all_names(&hosts),
            BTreeSet::from([vec!["one"], vec!["three"], vec!["four"]])
        );

        let ethers = parse_ethers(b"00:11:22:33:44:01 \xff\n00:11:22:33:44:02 two\n");
        assert_eq!(ethers.count(), 1);
    }

    #[test]
    fn aliases_are_one_host() {
        let hosts = collect(b"00:11:22:33:44:01 two\n", b"10.0.0.2 one two\n");
        assert_eq!(hosts.len(), 1);
        assert_eq!(names(&hosts[0]), ["one", "two"]);
        assert_eq!(hosts[0].macs, BTreeSet::from([mac(MAC1)]));
        assert_eq!(hosts[0].addresses, BTreeSet::from([ip("10.0.0.2")]));
    }

    #[test]
    fn a_name_on_several_lines_has_all_their_addresses() {
        let hosts = collect(b"", b"10.0.0.1 one\nfd00::1 one\n");
        assert_eq!(hosts.len(), 1);
        assert_eq!(
            hosts[0].addresses,
            BTreeSet::from([ip("10.0.0.1"), ip("fd00::1")])
        );
    }

    #[test]
    fn a_shared_address_does_not_join_hosts() {
        let hosts = collect(b"", b"10.0.0.1 one\n10.0.0.1 two\n");
        assert_eq!(
            all_names(&hosts),
            BTreeSet::from([vec!["one"], vec!["two"]])
        );
    }

    #[test]
    fn an_entry_matching_several_hosts_merges_them() {
        let ethers = b"00:11:22:33:44:01 one\n00:11:22:33:44:02 two\n";
        // The last line only matches through a name of a merged host.
        let hosts = collect(ethers, b"10.0.0.1 one two\n10.0.0.2 two three\n");
        assert_eq!(hosts.len(), 1);
        assert_eq!(names(&hosts[0]), ["one", "three", "two"]);
        assert_eq!(hosts[0].macs, BTreeSet::from([mac(MAC1), mac(MAC2)]));
        assert_eq!(
            hosts[0].addresses,
            BTreeSet::from([ip("10.0.0.1"), ip("10.0.0.2")])
        );
    }

    #[test]
    fn merging_keeps_the_latest_preferred_name_and_ignore() {
        let host = |name: &str, preferred: Option<&str>, ignore| Host {
            names: BTreeSet::from([name.to_owned()]),
            preferred_name: preferred.map(str::to_owned),
            ignore,
            ..Host::default()
        };

        let mut collector = Collector::default();
        collector.add(host("one", Some("old"), false));
        collector.add(host("one", Some("new"), false));
        collector.add(host("one", None, false));
        let hosts = collector.take();
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].preferred_name.as_deref(), Some("new"));

        collector.add(host("one", None, true));
        collector.add(host("one", None, false));
        assert!(collector.take().is_empty());
    }

    #[test]
    fn id_covers_addresses() {
        let id = |text: &[u8]| collect(b"", text)[0].id;
        assert_eq!(id(b"10.0.0.1 one"), id(b"10.0.0.1\tone # note"));
        assert_ne!(id(b"10.0.0.1 one"), id(b"10.0.0.2 one"));
        assert_ne!(id(b"10.0.0.1 one"), id(b"10.0.0.1 one\nfd00::1 one"));
    }

    #[test]
    fn unreadable_files_are_reported_once() {
        let mut reader = Reader::new(Memory::new().into());
        let custom = Path::new("/custom/hosts");
        let default = Path::new("/etc/hosts");

        assert!(reader.should_report(custom, io::ErrorKind::NotFound));
        assert!(!reader.should_report(custom, io::ErrorKind::NotFound));
        assert!(!reader.should_report(default, io::ErrorKind::NotFound));
        assert!(reader.should_report(default, io::ErrorKind::PermissionDenied));
        assert!(!reader.should_report(default, io::ErrorKind::PermissionDenied));
    }

    #[tokio::test]
    async fn a_missing_file_is_empty_until_it_appears() {
        let memory = Memory::new();
        memory.put("/ethers", b"ethers").unwrap();

        let mut reader = Reader::new(memory.clone().into());
        let hosts = Path::new("/hosts");
        let paths = Arc::from([PathBuf::from("/ethers"), hosts.to_owned()]);

        assert_eq!(reader.read(&paths).await, [&b"ethers"[..], b""]);
        assert_eq!(reader.unreadable, HashSet::from([hosts.to_owned()]));

        memory.put(hosts, b"hosts").unwrap();
        assert_eq!(reader.read(&paths).await, [&b"ethers"[..], b"hosts"]);
        assert!(reader.unreadable.is_empty());

        // Once it has been read, losing it is news again.
        assert!(reader.should_report(hosts, io::ErrorKind::NotFound));
    }
}
