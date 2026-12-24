use core::fmt;
use core::future;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use core::pin::pin;
use core::time::Duration;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use because::Context;
use lib::{Buffer, Outcome, Pinger, Response};
use tokio::sync::Mutex;
use tokio::time::{self, Instant};
use uuid::Uuid;

use crate::error::{Error, Message};
use crate::host_name_cache::{CacheNameResult, HostNameCache, Lookups};
use crate::hosts;
use crate::utils::error_chain;

const TIMEOUT: Duration = Duration::from_secs(10);
const NEXT: Duration = Duration::from_secs(1);
/// How long after it was sent a ping can still be replied to.
const EXPIRE: Duration = TIMEOUT.saturating_mul(2);

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PingResult {
    pub kind: PingKind,
    pub outcome: Outcome,
    pub code: u8,
    pub sequence: u16,
    pub rtt: Duration,
    pub sampled: Instant,
    pub target: IpAddr,
    pub source: IpAddr,
    pub dest: IpAddr,
    pub checksum: u16,
    pub expected_checksum: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PingKind {
    V4,
    V6,
}

impl fmt::Display for PingKind {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PingKind::V4 => write!(f, "ICMPv4"),
            PingKind::V6 => write!(f, "ICMPv6"),
        }
    }
}

#[derive(Default, Debug, Clone)]
#[non_exhaustive]
pub struct Pinged {
    pub errors: Vec<PingError>,
    pub results: Vec<PingResult>,
}

impl Pinged {
    pub fn result(&mut self, result: PingResult) {
        self.errors
            .retain(|e| e.kind.as_address() != Some(result.target));

        if let Some(r) = self.results.iter_mut().find(|r| r.target == result.target) {
            *r = result;
            return;
        }

        self.results.push(result);
        self.results.sort_by_key(|r| r.target);
    }

    /// Add a ping error, replacing any existing error of the same kind.
    pub fn error(&mut self, error: PingError) {
        if let PingErrorKind::Address(addr) = error.kind {
            self.results.retain(|r| r.target != addr);
        }

        if let Some(e) = self.errors.iter_mut().find(|e| e.kind == error.kind) {
            *e = error;
            return;
        }

        self.errors.retain(|e| e.kind != error.kind);
        self.errors.push(error);
        self.errors.sort_by(|a, b| a.kind.cmp(&b.kind));
    }
}

#[derive(Clone)]
pub struct State {
    /// Hosts that have been pinged.
    pub pinged: Arc<Mutex<HashMap<Uuid, Pinged>>>,
}

impl State {
    /// Construct a new empty state.
    #[inline]
    pub fn new() -> Self {
        Self {
            pinged: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

/// The kind of ping error.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum PingErrorKind {
    Address(IpAddr),
    Host(String),
}

impl PingErrorKind {
    /// Coerces to an address if possible.
    pub fn as_address(&self) -> Option<IpAddr> {
        match self {
            PingErrorKind::Address(addr) => Some(*addr),
            PingErrorKind::Host(_) => None,
        }
    }

    /// Coerces to a host name if possible.
    pub fn as_host(&self) -> Option<&str> {
        match self {
            PingErrorKind::Address(_) => None,
            PingErrorKind::Host(name) => Some(name),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PingError {
    pub error: String,
    pub kind: PingErrorKind,
    pub sampled: Instant,
}

/// The socket used for one version of ICMP.
struct Socket {
    /// The pinger, or why there is none.
    pinger: Result<Pinger, String>,
    buf: Buffer,
}

impl Socket {
    fn new(kind: PingKind, pinger: Result<Pinger, lib::Error>) -> Self {
        let pinger = pinger.map_err(|error| {
            let error = unavailable(kind, &error);
            tracing::warn!("{error}");
            error
        });

        Self {
            pinger,
            buf: Buffer::new(),
        }
    }

    fn ping(&mut self, address: IpAddr, data: &[u8]) -> Result<(), String> {
        let pinger = self.pinger.as_ref().map_err(String::clone)?;

        pinger
            .ping(&mut self.buf, address, data)
            .map_err(|error| error_chain(&error))?;

        Ok(())
    }

    /// Receive the next response, which never happens without a pinger.
    async fn recv(&mut self) -> Result<Response, lib::Error> {
        match &self.pinger {
            Ok(pinger) => pinger.recv(&mut self.buf).await,
            Err(..) => future::pending().await,
        }
    }
}

fn unavailable(kind: PingKind, error: &lib::Error) -> String {
    format!("{kind} is not available: {}", error_chain(error))
}

struct PingerService {
    v4: Socket,
    v6: Socket,
    id: u64,
}

impl PingerService {
    /// Construct the service, which needs at least one version of ICMP to work.
    fn new() -> Result<Self, Error> {
        let (v4, v6) = match (Pinger::v4(), Pinger::v6()) {
            (Err(v4), Err(v6)) => {
                tracing::error!("{}", unavailable(PingKind::V6, &v6));
                return Err(v4).context(Message::CreatingPinger(PingKind::V4));
            }
            pingers => pingers,
        };

        Ok(Self {
            v4: Socket::new(PingKind::V4, v4),
            v6: Socket::new(PingKind::V6, v6),
            id: 0,
        })
    }

    /// Ping an address, returning `None` if it is not one to be pinged.
    fn ping(&mut self, address: IpAddr) -> Result<Option<u64>, String> {
        let (socket, is_unicast) = match address {
            IpAddr::V4(ip) => (&mut self.v4, is_unicast_v4(&ip)),
            IpAddr::V6(ip) => (&mut self.v6, is_unicast_v6(&ip)),
        };

        if !is_unicast {
            return Ok(None);
        }

        let id = self.id;
        socket.ping(address, &id.to_be_bytes())?;
        self.id = self.id.wrapping_add(1);
        Ok(Some(id))
    }

    async fn wait_for_result(&mut self) -> Result<(Response, PingKind, u64), Error> {
        let (response, kind, b) = tokio::select! {
            r = self.v4.recv() => {
                (r.context(Message::ReceivingPing)?, PingKind::V4, &self.v4.buf)
            }
            r = self.v6.recv() => {
                (r.context(Message::ReceivingPing)?, PingKind::V6, &self.v6.buf)
            }
        };

        let bytes = *b.read::<[u8; 8]>().context(Message::ReadingPayload)?;
        let id = u64::from_be_bytes(bytes);
        Ok((response, kind, id))
    }
}

fn is_unicast_v4(addr: &Ipv4Addr) -> bool {
    !addr.is_multicast()
        && !addr.is_loopback()
        && !addr.is_link_local()
        && !addr.is_broadcast()
        && !addr.is_documentation()
        && !addr.is_unspecified()
}

fn is_unicast_v6(addr: &Ipv6Addr) -> bool {
    !addr.is_multicast()
        && !addr.is_loopback()
        && !addr.is_unicast_link_local()
        && !addr.is_unspecified()
}

pub(super) async fn new(state: State, hosts: hosts::State) -> Result<(), Error> {
    let mut service = PingerService::new()?;

    // A host cache.
    let mut cache = HostNameCache::new();
    // Update host list every 10 seconds.
    let mut host_update = time::interval(Duration::from_secs(10));
    // Working set of host ids.
    let mut new = HashSet::new();
    // Hosts we've already seen.
    let mut old = HashSet::new();
    // Domain lookup tasks.
    let mut lookups = Lookups::default();
    // Map of host ids to their domain pinger tasks.
    let mut domains = BTreeMap::<Uuid, Arc<CacheNameResult>>::new();
    // Pending pings.
    let mut deferred = Deferred::default();

    let mut tasks = Tasks::default();
    // Wakeup for next task.
    let mut sleep = pin!(time::sleep_until(Instant::now()));

    loop {
        if let Some(deadline) = tasks.next_deadline() {
            sleep.as_mut().reset(deadline);
        }

        tokio::select! {
            _ = host_update.tick() => {
                cache.evict_old().await;

                new.clear();

                for host in hosts.hosts().await.iter() {
                    new.insert(host.id);

                    if !lookups.contains(host.id) {
                        let lookup = cache.get(host).await;
                        lookups.start(host.id, lookup.get());
                    }
                }

                if new != old {
                    for id in old.difference(&new) {
                        lookups.cancel(*id);
                        tasks.remove_by_id(*id);
                        domains.remove(id);
                        deferred.remove_by_id(*id);
                        state.pinged.lock().await.remove(id);
                    }

                    old.clear();
                    old.extend(new.iter().copied());
                }
            }
            Some((id, result)) = lookups.next() => {
                let new = match result {
                    Ok(new) => new,
                    Err(error) => {
                        tracing::error!(?id, "Name lookup failed, trying again at the next update: {}", error_chain(&error));
                        continue;
                    }
                };

                if let Some(old) = domains.get(&id) && *new == **old {
                    continue;
                }

                tracing::info!(?id, ?new, "Domain updates");

                tasks.remove_by_id(id);
                deferred.remove_by_id(id);

                let mut pinged = state.pinged.lock().await;
                let p = pinged.entry(id).or_default();

                p.errors.clear();
                p.results.clear();

                let now = Instant::now();

                for error in new.errors.iter() {
                    p.error(PingError {
                        error: error.error.to_string(),
                        kind: PingErrorKind::Host(error.name.clone()),
                        sampled: now,
                    });
                }

                for &addr in new.addresses.iter() {
                    tracing::trace!(?id, ?addr, "scheduling ping");
                    tasks.insert(Key { id, addr, deadline: now }, What::Ping);
                }

                domains.insert(id, new.clone());
            }
            result = service.wait_for_result() => {
                let Ok((r, kind, id)) = result else {
                    continue;
                };

                let Some(k) = deferred.take(id, Instant::now()) else {
                    tracing::trace!(?id, "missing deferred ping response");
                    continue;
                };

                tracing::trace!(?id, ?k.id, ?k.addr, "received ping response");

                tasks.with_mut(k.id, k.addr, async |t| {
                    let now = Instant::now();

                    let mut pinged = state.pinged.lock().await;
                    let p = pinged.entry(k.id).or_default();

                    p.result(PingResult {
                        kind,
                        outcome: r.outcome,
                        code: r.code,
                        sequence: r.sequence,
                        rtt: now.saturating_duration_since(k.started),
                        sampled: now,
                        target: k.addr,
                        source: r.source,
                        dest: r.dest,
                        checksum: r.checksum,
                        expected_checksum: r.expected_checksum,
                    });

                    t.key.deadline = (k.started + NEXT).max(now);
                    t.what = What::Ping;
                }).await;
            }
            _ = sleep.as_mut(), if !tasks.is_empty() => {
                let now = Instant::now();

                let remove = tasks.next_task(async |t| {
                    match t.what {
                        What::Ping => {
                            tracing::trace!(?t, "pinging");

                            let ping_id = match service.ping(t.key.addr) {
                                Ok(ping_id) => ping_id,
                                Err(error) => {
                                    state.pinged.lock().await.entry(t.key.id).or_default().error(PingError {
                                        error,
                                        kind: PingErrorKind::Address(t.key.addr),
                                        sampled: now,
                                    });

                                    t.key.deadline = now + NEXT;
                                    t.what = What::Ping;
                                    return None;
                                }
                            };

                            let Some(ping_id) = ping_id else {
                                return Some(t.key);
                            };

                            deferred.insert(ping_id, Defer { id: t.key.id, addr: t.key.addr, started: now });

                            t.key.deadline = now + TIMEOUT;
                            t.what = What::Timeout;
                            None
                        }
                        What::Timeout => {
                            let mut p = state.pinged.lock().await;
                            let p = p.entry(t.key.id).or_default();

                            p.error(PingError {
                                error: String::from("timeout"),
                                kind: PingErrorKind::Address(t.key.addr),
                                sampled: now,
                            });

                            t.key.deadline = now + NEXT;
                            t.what = What::Ping;
                            None
                        }
                    }
                }).await;

                if let Some(key) = remove {
                    tasks.remove(key);
                }
            }
        }
    }
}

#[derive(Debug)]
enum What {
    Ping,
    Timeout,
}

#[derive(Debug)]
struct Task {
    key: Key,
    what: What,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    deadline: Instant,
    id: Uuid,
    addr: IpAddr,
}

#[derive(Debug, Clone, Copy)]
struct Defer {
    id: Uuid,
    addr: IpAddr,
    started: Instant,
}

/// Pings waiting for a reply, by the identifier they were sent with.
///
/// Identifiers are given out in the order pings are sent, so the first one is
/// the oldest.
#[derive(Default)]
struct Deferred {
    pings: BTreeMap<u64, Defer>,
}

impl Deferred {
    fn insert(&mut self, ping_id: u64, defer: Defer) {
        self.expire(defer.started);
        self.pings.insert(ping_id, defer);
    }

    /// Take the ping which was replied to, unless it is too old.
    fn take(&mut self, ping_id: u64, now: Instant) -> Option<Defer> {
        self.expire(now);
        self.pings.remove(&ping_id)
    }

    fn remove_by_id(&mut self, id: Uuid) {
        self.pings.retain(|_, d| d.id != id);
    }

    fn expire(&mut self, now: Instant) {
        while let Some(e) = self.pings.first_entry()
            && now.saturating_duration_since(e.get().started) >= EXPIRE
        {
            e.remove();
        }
    }
}

#[derive(Default)]
struct Tasks {
    modified: bool,
    tasks: HashMap<(Uuid, IpAddr), Task>,
    timeouts: BTreeSet<Key>,
}

impl Tasks {
    fn is_empty(&self) -> bool {
        self.timeouts.is_empty()
    }

    /// Get the next deadline.
    fn next_deadline(&mut self) -> Option<Instant> {
        if !self.modified {
            return None;
        }

        self.modified = false;
        Some(self.timeouts.first()?.deadline)
    }

    fn remove_by_id(&mut self, id: Uuid) {
        self.modified = true;

        self.tasks.retain(|_, t| {
            if t.key.id != id {
                return true;
            };

            self.timeouts.remove(&t.key);
            false
        });
    }

    fn insert(&mut self, key: Key, what: What) {
        self.modified = true;
        self.tasks.insert((key.id, key.addr), Task { key, what });
        self.timeouts.insert(key);
    }

    fn remove(&mut self, key: Key) -> Option<Task> {
        let t = self.tasks.remove(&(key.id, key.addr))?;
        self.modified = true;
        self.timeouts.remove(&t.key);
        Some(t)
    }

    /// Get and modify the next task.
    async fn next_task<O>(&mut self, f: impl AsyncFnOnce(&mut Task) -> O) -> O
    where
        O: Default,
    {
        let Some(key) = self.timeouts.pop_first() else {
            return O::default();
        };

        let Some(t) = self.tasks.get_mut(&(key.id, key.addr)) else {
            return O::default();
        };

        self.modified = true;
        let out = f(t).await;
        self.timeouts.insert(t.key);
        out
    }

    async fn with_mut(&mut self, id: Uuid, addr: IpAddr, f: impl AsyncFnOnce(&mut Task)) {
        let Some(t) = self.tasks.get_mut(&(id, addr)) else {
            return;
        };

        self.modified = true;
        self.timeouts.remove(&t.key);
        f(t).await;
        self.timeouts.insert(t.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Uuid = Uuid::from_u128(1);
    const B: Uuid = Uuid::from_u128(2);
    const ADDR1: IpAddr = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
    const ADDR2: IpAddr = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));

    const SECOND: Duration = Duration::from_secs(1);

    fn key(id: Uuid, addr: IpAddr, deadline: Instant) -> Key {
        Key { deadline, id, addr }
    }

    fn defer(id: Uuid, started: Instant) -> Defer {
        Defer {
            id,
            addr: ADDR1,
            started,
        }
    }

    #[test]
    fn deadline_is_reported_once_until_modified() {
        let now = Instant::now();
        let mut tasks = Tasks::default();
        assert!(tasks.is_empty());
        assert_eq!(tasks.next_deadline(), None);

        tasks.insert(key(A, ADDR1, now + SECOND), What::Ping);
        tasks.insert(key(B, ADDR1, now), What::Ping);
        assert_eq!(tasks.next_deadline(), Some(now));
        assert_eq!(tasks.next_deadline(), None);

        assert!(tasks.remove(key(B, ADDR1, now)).is_some());
        assert_eq!(tasks.next_deadline(), Some(now + SECOND));
    }

    #[tokio::test]
    async fn next_task_is_the_earliest_and_can_be_rescheduled() {
        let now = Instant::now();
        let mut tasks = Tasks::default();
        tasks.insert(key(A, ADDR1, now + SECOND), What::Ping);
        tasks.insert(key(A, ADDR2, now), What::Ping);

        let addr = tasks
            .next_task(async |t| {
                t.key.deadline = now + TIMEOUT;
                t.what = What::Timeout;
                Some(t.key.addr)
            })
            .await;

        assert_eq!(addr, Some(ADDR2));
        assert_eq!(tasks.next_deadline(), Some(now + SECOND));

        let addr = tasks.next_task(async |t| Some(t.key.addr)).await;
        assert_eq!(addr, Some(ADDR1));
        assert_eq!(tasks.timeouts.len(), 2);
    }

    #[tokio::test]
    async fn with_mut_moves_the_deadline() {
        let now = Instant::now();
        let mut tasks = Tasks::default();
        tasks.insert(key(A, ADDR1, now + TIMEOUT), What::Timeout);

        tasks
            .with_mut(A, ADDR1, async |t| t.key.deadline = now)
            .await;

        assert_eq!(tasks.next_deadline(), Some(now));
        assert_eq!(tasks.timeouts.len(), 1);

        tasks
            .with_mut(B, ADDR1, async |_| panic!("there is no such task"))
            .await;
    }

    #[test]
    fn remove_by_id_leaves_other_hosts() {
        let now = Instant::now();
        let mut tasks = Tasks::default();
        tasks.insert(key(A, ADDR1, now), What::Ping);
        tasks.insert(key(A, ADDR2, now), What::Timeout);
        tasks.insert(key(B, ADDR1, now + SECOND), What::Ping);

        tasks.remove_by_id(A);
        assert_eq!(tasks.tasks.len(), 1);
        assert_eq!(tasks.next_deadline(), Some(now + SECOND));

        tasks.remove_by_id(B);
        assert!(tasks.is_empty());
        assert!(tasks.tasks.is_empty());
    }

    #[test]
    fn reply_after_the_timeout_still_counts() {
        let now = Instant::now();
        let mut deferred = Deferred::default();
        deferred.insert(0, defer(A, now));

        let late = now + TIMEOUT + SECOND;
        assert!(deferred.take(0, late).is_some());
        assert!(deferred.take(0, late).is_none());
    }

    #[test]
    fn unanswered_pings_expire() {
        let now = Instant::now();
        let mut deferred = Deferred::default();
        deferred.insert(0, defer(A, now));
        deferred.insert(1, defer(B, now + SECOND));

        assert!(deferred.take(0, now + EXPIRE).is_none());
        assert!(deferred.take(1, now + EXPIRE).is_some());
    }

    #[test]
    fn pings_to_a_host_that_is_down_do_not_pile_up() {
        let mut now = Instant::now();
        let mut deferred = Deferred::default();

        for ping_id in 0..1000 {
            deferred.insert(ping_id, defer(A, now));
            now += TIMEOUT + NEXT;
        }

        assert_eq!(deferred.pings.len(), 2);
    }

    #[test]
    fn removed_hosts_have_no_pending_pings() {
        let now = Instant::now();
        let mut deferred = Deferred::default();
        deferred.insert(0, defer(A, now));
        deferred.insert(1, defer(B, now));

        deferred.remove_by_id(A);
        assert!(deferred.take(0, now).is_none());
        assert!(deferred.take(1, now).is_some());
    }
}
