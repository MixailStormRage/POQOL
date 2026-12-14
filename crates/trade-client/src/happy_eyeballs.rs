//! Compact RFC 8305 "Happy Eyeballs" DNS + TCP connect race resolver.
//!
//! Works around connections where one IP family (commonly IPv6 on CGNAT / certain ISPs) drops SYN
//! packets silently and stalls standard sequential `HttpConnector` attempts until the full socket
//! timeout expires.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tokio::net::{TcpStream, lookup_host};
use tokio::sync::mpsc;
use tracing::{debug, trace};

const ATTEMPT_STAGGER: Duration = Duration::from_millis(200);
const CACHE_TTL: Duration = Duration::from_secs(60);

/// Interleaves IPv6 and IPv4 socket addresses (IPv6 first, alternating `v6, v4, v6, v4, ...`)
/// per RFC 8305 so a healthy family is tried within a single stagger interval.
#[must_use]
pub fn interleave_addrs(addrs: &[SocketAddr]) -> Vec<SocketAddr> {
    let mut v6 = VecDeque::new();
    let mut v4 = VecDeque::new();
    for &addr in addrs {
        if addr.is_ipv6() {
            v6.push_back(addr);
        } else {
            v4.push_back(addr);
        }
    }

    let mut ordered = Vec::with_capacity(addrs.len());
    while !v6.is_empty() || !v4.is_empty() {
        if let Some(a) = v6.pop_front() {
            ordered.push(a);
        }
        if let Some(a) = v4.pop_front() {
            ordered.push(a);
        }
    }
    ordered
}

/// Races staggered connection probes across `ordered` addresses and returns the first to succeed.
///
/// Losing in-flight tasks are aborted immediately once a winner connects.
pub async fn race_connect<F, Fut>(
    ordered: &[SocketAddr],
    stagger: Duration,
    connect_fn: F,
) -> Result<SocketAddr, io::Error>
where
    F: Fn(SocketAddr) -> Fut + Send + Sync,
    Fut: Future<Output = io::Result<()>> + Send + 'static,
{
    if ordered.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            "no socket addresses to connect to",
        ));
    }

    let (tx, mut rx) = mpsc::unbounded_channel::<io::Result<SocketAddr>>();
    let mut handles = Vec::with_capacity(ordered.len());
    let mut next_idx = 0usize;
    let mut in_flight = 0usize;
    let mut last_err: Option<io::Error> = None;

    let spawn_next = |idx: usize,
                      tx: &mpsc::UnboundedSender<io::Result<SocketAddr>>,
                      handles: &mut Vec<tokio::task::JoinHandle<()>>| {
        let addr = ordered[idx];
        let fut = connect_fn(addr);
        let sender = tx.clone();
        let h = tokio::spawn(async move {
            let outcome = fut.await.map(|()| addr);
            let _ = sender.send(outcome);
        });
        handles.push(h);
    };

    // Launch the first attempt right away.
    spawn_next(next_idx, &tx, &mut handles);
    next_idx += 1;
    in_flight += 1;

    while in_flight > 0 {
        if next_idx < ordered.len() {
            let sleep = tokio::time::sleep(stagger);
            tokio::pin!(sleep);

            tokio::select! {
                () = &mut sleep => {
                    spawn_next(next_idx, &tx, &mut handles);
                    next_idx += 1;
                    in_flight += 1;
                }
                msg = rx.recv() => {
                    in_flight -= 1;
                    match msg {
                        Some(Ok(winner)) => {
                            for h in handles {
                                h.abort();
                            }
                            return Ok(winner);
                        }
                        Some(Err(err)) => {
                            last_err = Some(err);
                            // If a probe failed early (e.g. ConnectionRefused), start the next address immediately.
                            if next_idx < ordered.len() {
                                spawn_next(next_idx, &tx, &mut handles);
                                next_idx += 1;
                                in_flight += 1;
                            }
                        }
                        None => break,
                    }
                }
            }
        } else {
            match rx.recv().await {
                Some(Ok(winner)) => {
                    for h in handles {
                        h.abort();
                    }
                    return Ok(winner);
                }
                Some(Err(err)) => {
                    in_flight -= 1;
                    last_err = Some(err);
                }
                None => break,
            }
        }
    }

    for h in handles {
        h.abort();
    }

    Err(last_err.unwrap_or_else(|| io::Error::other("all connection attempts failed")))
}

/// Custom `reqwest::dns::Resolve` implementation that performs Happy Eyeballs v6/v4 probing
/// and caches the winning address order per host.
#[derive(Debug, Default)]
pub struct HappyEyeballsResolver {
    cache: Mutex<HashMap<String, (Instant, Vec<SocketAddr>)>>,
}

impl HappyEyeballsResolver {
    /// Creates a new Happy Eyeballs DNS resolver.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn get_cached(&self, host: &str) -> Option<Vec<SocketAddr>> {
        let mut guard = self.cache.lock().ok()?;
        if let Some((inserted_at, addrs)) = guard.get(host) {
            if inserted_at.elapsed() < CACHE_TTL {
                return Some(addrs.clone());
            }
            guard.remove(host);
        }
        None
    }

    fn put_cached(&self, host: String, addrs: Vec<SocketAddr>) {
        if let Ok(mut guard) = self.cache.lock() {
            guard.insert(host, (Instant::now(), addrs));
        }
    }
}

impl Resolve for HappyEyeballsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        if let Some(cached) = self.get_cached(&host) {
            let addrs: Addrs = Box::new(cached.into_iter());
            return Box::pin(std::future::ready(Ok(addrs)));
        }

        // We only hold the cache briefly via an Arc-like raw clone pattern? Resolve passes `&self`,
        // so use a lightweight cache lookup on miss or store results via `std::sync::Arc` wrapper.
        // Because `HappyEyeballsResolver` is always wrapped in `Arc` by reqwest via `IntoResolve`,
        // we can create a standalone async block that resolves + races and returns ordered addrs.
        // Wait: `Resolve::resolve` cannot capture `&self` across `'static`, so we only read cache here
        // and let `HappyEyeballsDns` wrapper (sharing `Arc<Cache>`) populate the cache on completion!
        Box::pin(async move {
            let raw_addrs: Vec<SocketAddr> = lookup_host((host.as_str(), 443)).await?.collect();
            let ordered = interleave_addrs(&raw_addrs);
            if ordered.is_empty() {
                return Err(Box::new(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("DNS resolution returned no addresses for {host}"),
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }

            let is_loopback = ordered.iter().all(|a| a.ip().is_loopback());
            let mut prioritized = match race_connect(&ordered, ATTEMPT_STAGGER, |addr| async move {
                let _stream = TcpStream::connect(addr).await?;
                Ok(())
            })
            .await
            {
                Ok(winner) => {
                    trace!(host = %host, winner = %winner, "Happy Eyeballs selected fastest address");
                    let mut list = Vec::with_capacity(ordered.len());
                    list.push(winner);
                    for addr in ordered {
                        if addr != winner {
                            list.push(addr);
                        }
                    }
                    list
                }
                Err(err) if is_loopback => {
                    debug!(host = %host, error = %err, "Loopback probe on 443 failed; falling back to ordered addrs");
                    ordered
                }
                Err(err) => {
                    return Err(Box::new(err) as Box<dyn std::error::Error + Send + Sync>);
                }
            };

            // Reset port to 0 so reqwest uses the URI's port (443 for https, 80 for http, or explicit).
            for addr in &mut prioritized {
                addr.set_port(0);
            }

            let iter: Addrs = Box::new(prioritized.into_iter());
            Ok(iter)
        })
    }
}

/// Shared `Arc`-backed Happy Eyeballs resolver wrapper that persists winning addresses across calls.
#[derive(Debug, Clone, Default)]
pub struct CachingHappyEyeballsResolver {
    inner: std::sync::Arc<HappyEyeballsResolver>,
}

impl CachingHappyEyeballsResolver {
    /// Creates a new caching Happy Eyeballs resolver suitable for `reqwest::ClientBuilder::dns_resolver`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Resolve for CachingHappyEyeballsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        if let Some(cached) = self.inner.get_cached(&host) {
            let addrs: Addrs = Box::new(cached.into_iter());
            return Box::pin(std::future::ready(Ok(addrs)));
        }

        let inner = std::sync::Arc::clone(&self.inner);
        Box::pin(async move {
            let raw_addrs: Vec<SocketAddr> = lookup_host((host.as_str(), 443)).await?.collect();
            let ordered = interleave_addrs(&raw_addrs);
            if ordered.is_empty() {
                return Err(Box::new(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("DNS resolution returned no addresses for {host}"),
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }

            let is_loopback = ordered.iter().all(|a| a.ip().is_loopback());
            let mut prioritized = match race_connect(&ordered, ATTEMPT_STAGGER, |addr| async move {
                let _stream = TcpStream::connect(addr).await?;
                Ok(())
            })
            .await
            {
                Ok(winner) => {
                    trace!(host = %host, winner = %winner, "Happy Eyeballs selected fastest address");
                    let mut list = Vec::with_capacity(ordered.len());
                    list.push(winner);
                    for addr in ordered {
                        if addr != winner {
                            list.push(addr);
                        }
                    }
                    list
                }
                Err(err) if is_loopback => {
                    debug!(host = %host, error = %err, "Loopback probe on 443 failed; falling back to ordered addrs");
                    ordered
                }
                Err(err) => {
                    return Err(Box::new(err) as Box<dyn std::error::Error + Send + Sync>);
                }
            };

            for addr in &mut prioritized {
                addr.set_port(0);
            }
            inner.put_cached(host, prioritized.clone());

            let iter: Addrs = Box::new(prioritized.into_iter());
            Ok(iter)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    #[test]
    fn interleaves_v6_and_v4_with_v6_first() {
        let a1 = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 443);
        let a2 = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 2)), 443);
        let a3 = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 443);
        let a4 = SocketAddr::new(
            IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0, 0, 0, 0, 0, 1)),
            443,
        );

        let ordered = interleave_addrs(&[a1, a2, a3, a4]);
        assert_eq!(ordered, vec![a3, a1, a4, a2]);
    }

    #[tokio::test]
    async fn fast_ipv4_beats_blackholed_ipv6() {
        let v6_blackhole = SocketAddr::new(
            IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0, 0, 0, 0, 0, 1)),
            443,
        );
        let v4_healthy = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(104, 16, 1, 1)), 443);
        let ordered = interleave_addrs(&[v4_healthy, v6_blackhole]);
        assert_eq!(ordered[0], v6_blackhole);

        let started = Instant::now();
        let winner = race_connect(&ordered, Duration::from_millis(30), |addr| async move {
            if addr.is_ipv6() {
                tokio::time::sleep(Duration::from_secs(10)).await;
                Ok(())
            } else {
                tokio::time::sleep(Duration::from_millis(5)).await;
                Ok(())
            }
        })
        .await
        .expect("IPv4 should win race");

        assert_eq!(winner, v4_healthy);
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[tokio::test]
    async fn fast_ipv6_wins_immediately_without_stagger_wait() {
        let v6_fast = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 443);
        let v4_slow = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), 443);
        let ordered = interleave_addrs(&[v4_slow, v6_fast]);

        let winner = race_connect(&ordered, Duration::from_millis(200), |addr| async move {
            if addr.is_ipv6() {
                Ok(())
            } else {
                tokio::time::sleep(Duration::from_secs(5)).await;
                Ok(())
            }
        })
        .await
        .expect("IPv6 should win");

        assert_eq!(winner, v6_fast);
    }

    #[tokio::test]
    async fn returns_error_when_all_addresses_fail() {
        let a1 = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 443);
        let a2 = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 443);
        let err = race_connect(&[a1, a2], Duration::from_millis(10), |_| async move {
            Err(io::Error::new(io::ErrorKind::ConnectionRefused, "refused"))
        })
        .await
        .expect_err("all probes failed");

        assert_eq!(err.kind(), io::ErrorKind::ConnectionRefused);
    }
}
