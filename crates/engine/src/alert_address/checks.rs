//! What the Setup tab checks from this PC (brief ALG-7 rule F7, PICK 23): what the alert domain points to (its DNS A
//! records), and this PC's address on its own network, which the router's forwarding rule names. It cannot test from
//! outside: Let's Encrypt's check proves the domain, router and firewall, and TradingView's first message the rest.

use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use jiff::Timestamp;
use serde::Serialize;

use domain::alert_address::AlertDomain;

/// How long a DNS lookup may take.
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);
/// A documentation address (RFC 5737) that is never reached: "connecting" a UDP socket to it sends nothing, but makes
/// the operating system pick the address this PC uses on its network.
const ROUTE_PROBE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 9);

type LookupFn = dyn Fn(String) -> BoxFuture<'static, io::Result<Vec<IpAddr>>> + Send + Sync;

/// Looks up a domain's addresses: the computer's resolver in the app, a fixed answer in tests (an I/O boundary,
/// standard 3.3).
#[derive(Clone)]
pub struct Lookup(Arc<LookupFn>);

impl Lookup {
    pub fn new(lookup: impl Fn(String) -> BoxFuture<'static, io::Result<Vec<IpAddr>>> + Send + Sync + 'static) -> Self {
        Self(Arc::new(lookup))
    }

    /// The computer's own resolver.
    pub fn system() -> Self {
        Self::new(|domain: String| {
            Box::pin(async move {
                let addresses = tokio::net::lookup_host((domain.as_str(), 443)).await?;
                Ok(addresses.map(|address| address.ip()).collect())
            })
        })
    }

    async fn addresses(&self, domain: &str) -> io::Result<Vec<IpAddr>> {
        (self.0)(domain.to_owned()).await
    }
}

impl fmt::Debug for Lookup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Lookup")
    }
}

/// What the alert domain pointed to when last checked (rule F7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DnsCheck {
    /// Its IPv4 addresses (A records); the static address the router has.
    PointsTo { addresses: Vec<Ipv4Addr>, checked_at: Timestamp },
    /// It has only IPv6 addresses, and TradingView does not send to IPv6 (rule F1).
    Ipv6Only { checked_at: Timestamp },
    /// It does not resolve from this PC.
    NotFound { problem: String, checked_at: Timestamp },
}

/// Looks the domain up, within 5 seconds.
pub async fn check_domain(lookup: &Lookup, domain: &AlertDomain, now: Timestamp) -> DnsCheck {
    let answer = tokio::time::timeout(LOOKUP_TIMEOUT, lookup.addresses(domain.as_str())).await;
    let addresses = match answer {
        Ok(Ok(addresses)) => addresses,
        Ok(Err(e)) => return DnsCheck::NotFound { problem: lookup_words(&e), checked_at: now },
        Err(_) => {
            return DnsCheck::NotFound { problem: "the lookup took more than 5 seconds".to_owned(), checked_at: now };
        }
    };
    let mut v4: Vec<Ipv4Addr> = addresses
        .iter()
        .filter_map(|address| match address {
            IpAddr::V4(v4) => Some(*v4),
            IpAddr::V6(v6) => v6.to_ipv4_mapped(),
        })
        .collect();
    v4.sort_unstable();
    v4.dedup();
    match (v4.is_empty(), addresses.is_empty()) {
        (false, _) => DnsCheck::PointsTo { addresses: v4, checked_at: now },
        (true, false) => DnsCheck::Ipv6Only { checked_at: now },
        (true, true) => DnsCheck::NotFound { problem: "it has no address".to_owned(), checked_at: now },
    }
}

fn lookup_words(error: &io::Error) -> String {
    let text = error.to_string();
    // The resolver's own words, such as "failed to lookup address information: Name or service not known".
    match text.split_once(": ") {
        Some((_, rest)) if !rest.is_empty() => rest.to_owned(),
        _ => text,
    }
}

/// This PC's IPv4 address on its network (such as 192.168.1.20), for the router's forwarding rule; `None` when it has
/// no route out.
pub fn lan_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)).ok()?;
    socket.connect(ROUTE_PROBE).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) if !address.is_loopback() && !address.is_unspecified() => Some(address),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answering(answer: io::Result<Vec<IpAddr>>) -> Lookup {
        let answer = Arc::new(std::sync::Mutex::new(Some(answer)));
        Lookup::new(move |_domain: String| {
            let answer = answer.lock().unwrap().take().expect("asked once");
            Box::pin(async move { answer })
        })
    }

    fn domain() -> AlertDomain {
        AlertDomain::parse("alerts.yourdomain.example").unwrap()
    }

    fn now() -> Timestamp {
        "2026-12-15T10:40:30Z".parse().unwrap()
    }

    #[tokio::test]
    async fn f7_reads_the_domains_ipv4_addresses() {
        let lookup = answering(Ok(vec![
            "203.0.113.24".parse().unwrap(),
            "2001:db8::24".parse().unwrap(),
            "203.0.113.24".parse().unwrap(),
        ]));
        let addresses = vec![Ipv4Addr::new(203, 0, 113, 24)];
        assert_eq!(check_domain(&lookup, &domain(), now()).await, DnsCheck::PointsTo { addresses, checked_at: now() });
    }

    #[tokio::test]
    async fn f1_an_ipv6_only_domain_is_named_as_such() {
        let lookup = answering(Ok(vec!["2001:db8::24".parse().unwrap()]));
        assert_eq!(check_domain(&lookup, &domain(), now()).await, DnsCheck::Ipv6Only { checked_at: now() });
    }

    #[tokio::test]
    async fn f7_a_name_that_does_not_resolve_says_why() {
        let error = io::Error::other("failed to lookup address information: Name or service not known");
        let check = check_domain(&answering(Err(error)), &domain(), now()).await;
        let problem = "Name or service not known".to_owned();
        assert_eq!(check, DnsCheck::NotFound { problem, checked_at: now() });
    }
}
