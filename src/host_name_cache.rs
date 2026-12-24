use core::net::IpAddr;
use core::time::Duration;
use std::collections::{BTreeSet, HashMap, hash_map};
use std::io;
use std::net::ToSocketAddrs;
use std::sync::Arc;
use std::time::Instant;

use tokio::sync::RwLock;
use tokio::task::{self, AbortHandle, JoinError, JoinHandle, JoinSet};
use uuid::Uuid;

use crate::hosts::Host;

/// A cache of looked up host names.
pub struct HostNameCache {
    map: Arc<RwLock<HashMap<Uuid, HostNameEntry>>>,
}

impl HostNameCache {
    /// Construct a new host name cache.
    pub fn new() -> Self {
        Self {
            map: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Get an entry from the cache.
    pub async fn get(&self, host: &Host) -> HostNameCacheLookup {
        {
            let map = self.map.read().await;

            if let Some(entry) = map.get(&host.id) {
                return HostNameCacheLookup {
                    kind: InnerKind::Found {
                        results: entry.results.clone(),
                    },
                };
            }
        }

        let names = host.names.clone();

        let addresses = host.addresses.clone();

        let handle = task::spawn_blocking(move || {
            resolve(names, addresses, |name| {
                Ok((name, 0).to_socket_addrs()?.map(|addr| addr.ip()).collect())
            })
        });

        HostNameCacheLookup {
            kind: InnerKind::Handle {
                id: host.id,
                map: self.map.clone(),
                handle,
            },
        }
    }

    /// Evict old entries.
    pub async fn evict_old(&mut self) {
        const DURATION: Duration = Duration::from_secs(15);

        let now = Instant::now();

        let mut map = self.map.write().await;
        map.retain(move |_, entry| now.saturating_duration_since(entry.last) <= DURATION);
    }
}

/// Look up every name, adding what they resolve to to the listed addresses.
///
/// Names which fail to resolve are only errors if no address is listed.
fn resolve(
    names: BTreeSet<String>,
    listed: BTreeSet<IpAddr>,
    lookup: impl Fn(&str) -> io::Result<Vec<IpAddr>>,
) -> (Vec<NameError>, Vec<IpAddr>) {
    let has_listed = !listed.is_empty();
    let mut errors = Vec::new();
    let mut addresses = listed;

    for name in names {
        match lookup(&name) {
            Ok(found) => addresses.extend(found),
            Err(error) if has_listed => {
                tracing::debug!("{name}: Using listed addresses: {error}");
            }
            Err(error) => errors.push(NameError {
                name,
                error: format!("{error}"),
            }),
        }
    }

    (errors, addresses.into_iter().collect())
}

/// A result from a cache name lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheNameResult {
    pub errors: Vec<NameError>,
    pub addresses: Vec<IpAddr>,
}

/// A name lookup error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameError {
    /// The name that was looked up.
    pub name: String,
    /// The error during name resolution.
    pub error: String,
}

/// A cache lookup.
pub struct HostNameCacheLookup {
    kind: InnerKind,
}

impl HostNameCacheLookup {
    /// Get the results of the lookup.
    pub async fn get(self) -> Result<Arc<CacheNameResult>, JoinError> {
        match self.kind {
            InnerKind::Found { results } => Ok(results),
            InnerKind::Handle { id, map, handle } => {
                let (errors, addresses) = handle.await?;

                let results = Arc::<CacheNameResult>::from(CacheNameResult { errors, addresses });
                let mut map = map.write().await;

                map.insert(
                    id,
                    HostNameEntry {
                        results: results.clone(),
                        last: Instant::now(),
                    },
                );

                Ok(results)
            }
        }
    }
}

/// Lookups under way, of which each host has at most one.
#[derive(Default)]
pub struct Lookups {
    tasks: JoinSet<Result<Arc<CacheNameResult>, JoinError>>,
    by_host: HashMap<Uuid, AbortHandle>,
}

impl Lookups {
    pub fn contains(&self, id: Uuid) -> bool {
        self.by_host.contains_key(&id)
    }

    /// Start a lookup, unless the host already has one.
    pub fn start(
        &mut self,
        id: Uuid,
        lookup: impl Future<Output = Result<Arc<CacheNameResult>, JoinError>> + Send + 'static,
    ) {
        if let hash_map::Entry::Vacant(e) = self.by_host.entry(id) {
            e.insert(self.tasks.spawn(lookup));
        }
    }

    /// Cancel the lookup of a host, whose result is never returned.
    pub fn cancel(&mut self, id: Uuid) {
        if let Some(task) = self.by_host.remove(&id) {
            task.abort();
        }
    }

    /// Wait for the next lookup to end, or return `None` if there are none.
    ///
    /// This is cancel safe.
    pub async fn next(&mut self) -> Option<(Uuid, Result<Arc<CacheNameResult>, JoinError>)> {
        loop {
            let (task, result) = match self.tasks.join_next_with_id().await? {
                Ok(output) => output,
                Err(error) => (error.id(), Err(error)),
            };

            // The task of a cancelled lookup belongs to no host, even if it had
            // already ended by then.
            if let Some((id, _)) = self.by_host.extract_if(|_, t| t.id() == task).next() {
                return Some((id, result));
            }
        }
    }
}

enum InnerKind {
    Found {
        results: Arc<CacheNameResult>,
    },
    Handle {
        id: Uuid,
        map: Arc<RwLock<HashMap<Uuid, HostNameEntry>>>,
        handle: JoinHandle<(Vec<NameError>, Vec<IpAddr>)>,
    },
}

struct HostNameEntry {
    results: Arc<CacheNameResult>,
    last: Instant,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(name: &str) -> io::Result<Vec<IpAddr>> {
        match name {
            "known" => Ok(vec![ip("10.0.0.1"), ip("fd00::1")]),
            _ => Err(io::Error::other("unknown name")),
        }
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn run(names: &[&str], listed: &[&str]) -> (Vec<NameError>, Vec<IpAddr>) {
        resolve(
            names.iter().map(|&n| n.to_owned()).collect(),
            listed.iter().map(|&a| ip(a)).collect(),
            lookup,
        )
    }

    #[test]
    fn listed_addresses_join_resolved_ones_without_duplicates() {
        let (errors, addresses) = run(&["known"], &["10.0.0.1", "10.0.0.2"]);
        assert!(errors.is_empty());
        assert_eq!(addresses, [ip("10.0.0.1"), ip("10.0.0.2"), ip("fd00::1")]);
    }

    #[test]
    fn unresolved_name_with_a_listed_address_is_no_error() {
        let (errors, addresses) = run(&["unknown"], &["10.0.0.2"]);
        assert!(errors.is_empty());
        assert_eq!(addresses, [ip("10.0.0.2")]);
    }

    #[test]
    fn unresolved_name_without_a_listed_address_is_an_error() {
        let (errors, addresses) = run(&["known", "unknown"], &[]);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].name, "unknown");
        assert_eq!(addresses, [ip("10.0.0.1"), ip("fd00::1")]);
    }

    const A: Uuid = Uuid::from_u128(1);
    const B: Uuid = Uuid::from_u128(2);

    fn found(address: &str) -> Result<Arc<CacheNameResult>, JoinError> {
        Ok(Arc::new(CacheNameResult {
            errors: Vec::new(),
            addresses: vec![ip(address)],
        }))
    }

    #[tokio::test]
    async fn a_host_has_one_lookup_at_a_time() {
        let mut lookups = Lookups::default();
        lookups.start(A, async { found("10.0.0.1") });
        lookups.start(A, async { found("10.0.0.2") });
        assert!(lookups.contains(A));

        let (id, result) = lookups.next().await.unwrap();
        assert_eq!(id, A);
        assert_eq!(result.unwrap().addresses, [ip("10.0.0.1")]);
        assert!(!lookups.contains(A));
        assert!(lookups.next().await.is_none());
    }

    #[tokio::test]
    async fn a_cancelled_lookup_has_no_result() {
        let mut lookups = Lookups::default();
        lookups.start(A, async { found("10.0.0.1") });
        lookups.start(B, async { found("10.0.0.2") });
        // Both have ended, but neither result was taken.
        task::yield_now().await;
        lookups.cancel(A);
        assert!(!lookups.contains(A));

        let (id, _) = lookups.next().await.unwrap();
        assert_eq!(id, B);
        assert!(lookups.next().await.is_none());
    }

    #[tokio::test]
    async fn a_lookup_started_after_cancelling_replaces_it() {
        let mut lookups = Lookups::default();
        lookups.start(A, async { found("10.0.0.1") });
        task::yield_now().await;
        lookups.cancel(A);
        lookups.start(A, async { found("10.0.0.2") });

        let (_, result) = lookups.next().await.unwrap();
        assert_eq!(result.unwrap().addresses, [ip("10.0.0.2")]);
        assert!(lookups.next().await.is_none());
    }

    #[tokio::test]
    async fn a_failed_lookup_can_be_started_again() {
        let mut lookups = Lookups::default();
        lookups.start(A, async { panic!("lookup failed") });

        let (id, result) = lookups.next().await.unwrap();
        assert_eq!(id, A);
        assert!(result.is_err());

        lookups.start(A, async { found("10.0.0.1") });
        assert!(lookups.next().await.unwrap().1.is_ok());
    }
}
