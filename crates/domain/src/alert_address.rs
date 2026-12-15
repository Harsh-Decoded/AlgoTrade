//! The alert address on the owner's domain (brief ALG-7 part 7b, rules F1-F10; decision 0030): the domain name, the
//! port on this PC and the senders the app checks before it listens to the internet, and when its certificate is
//! renewed. Pure: no I/O and no clock (the caller gives the time).

use std::collections::HashSet;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr};

use jiff::{SignedDuration, Timestamp};

/// Rule F2: the four addresses TradingView sends webhooks from (TradingView's documents, read 2026-12-15).
pub const TRADINGVIEW_SENDERS: [Ipv4Addr; 4] = [
    Ipv4Addr::new(52, 89, 214, 238),
    Ipv4Addr::new(34, 212, 75, 30),
    Ipv4Addr::new(54, 218, 53, 128),
    Ipv4Addr::new(52, 32, 178, 7),
];
/// Rule F4: Let's Encrypt's production directory, where the certificate comes from (Let's Encrypt's documents, read
/// 2026-12-15).
pub const LETS_ENCRYPT_DIRECTORY: &str = "https://acme-v02.api.letsencrypt.org/directory";
/// Rule F3: TradingView sends only to ports 80 and 443, and 80 would carry the secret codes unencrypted.
pub const PUBLIC_PORT: u16 = 443;
/// Rule F3: the lowest port on this PC the router may forward to.
pub const LOWEST_PORT: u16 = 1024;
/// Rule F5: the most addresses the sender list holds (TradingView has four).
pub const MAX_SENDERS: usize = 16;
/// Rule F8: a failed renewal is tried again after this long.
pub const RENEWAL_RETRY: SignedDuration = SignedDuration::from_hours(6);
/// Rule F8: a failing renewal alerts once a day once fewer whole days than this are left.
pub const RENEWAL_ALERT_DAYS: i64 = 14;
/// Rule F8: one renewal alert a day.
const RENEWAL_ALERT_EVERY: SignedDuration = SignedDuration::from_hours(24);
/// The longest domain name (RFC 1035).
const MAX_DOMAIN_LEN: usize = 253;
/// The longest part of a domain name between dots (RFC 1035).
const MAX_LABEL_LEN: usize = 63;

/// Rule F1: a name under the owner's own domain, such as "alerts.yourdomain.example": two or more parts of letters,
/// digits and '-', kept in lower case.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AlertDomain(String);

/// Why a text is not an alert domain. The words are shown next to the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DomainError {
    #[error("Type the alert domain, such as alerts.yourdomain.example.")]
    Empty,
    #[error("Type the name only, without https:// or a path, such as alerts.yourdomain.example.")]
    NotAName,
    #[error("A domain name is at most 253 characters long.")]
    TooLong,
    #[error("Type a domain name, not an IP address: the certificate is for a name.")]
    IpAddress,
    #[error("Type the whole name with its domain, such as alerts.yourdomain.example.")]
    OneLabel,
    #[error("Each part between dots is 1 to 63 letters, digits or '-', and does not start or end with '-'.")]
    BadLabel,
}

impl AlertDomain {
    /// Reads a domain name; spaces around it and a final dot are dropped and letters are lower-cased.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let text = text.trim();
        let text = text.strip_suffix('.').unwrap_or(text).to_ascii_lowercase();
        if text.is_empty() {
            return Err(DomainError::Empty);
        }
        if text.contains(['/', ':', ' ', '@', '?', '#']) {
            return Err(DomainError::NotAName);
        }
        if text.len() > MAX_DOMAIN_LEN {
            return Err(DomainError::TooLong);
        }
        if text.parse::<IpAddr>().is_ok() {
            return Err(DomainError::IpAddress);
        }
        let labels: Vec<&str> = text.split('.').collect();
        if labels.len() < 2 {
            return Err(DomainError::OneLabel);
        }
        if !labels.iter().all(|label| is_label(label)) {
            return Err(DomainError::BadLabel);
        }
        // A name whose last part is all digits reads as a broken IP address, which no domain has.
        if labels.last().is_some_and(|tld| tld.chars().all(|c| c.is_ascii_digit())) {
            return Err(DomainError::IpAddress);
        }
        Ok(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The address TradingView posts to: "https://alerts.yourdomain.example/hooks/tradingview".
    pub fn alert_address(&self, path: &str) -> String {
        format!("https://{}{path}", self.0)
    }
}

impl fmt::Display for AlertDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn is_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= MAX_LABEL_LEN
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Rule F3: the port on this PC that the router forwards public port 443 to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InternetPort(u16);

/// Why a number is not a port for the alert address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PortError {
    #[error("Type a port from 1024 to 65535.")]
    OutOfRange,
    #[error("Port {0} is the receiver for this PC's own tools; choose another port, such as {other}.", other = suggested_port(*.0))]
    LocalReceiver(u16),
}

/// The port the screens suggest: 8443, unless that is the local receiver's (then 9443).
pub const fn suggested_port(local_receiver: u16) -> u16 {
    if local_receiver == 8443 { 9443 } else { 8443 }
}

impl InternetPort {
    /// Reads the port; `local_receiver` is the port of the receiver on 127.0.0.1 (rule F6), which it may not share.
    pub fn parse(port: i64, local_receiver: u16) -> Result<Self, PortError> {
        let port = u16::try_from(port).ok().filter(|p| *p >= LOWEST_PORT).ok_or(PortError::OutOfRange)?;
        if port == local_receiver {
            return Err(PortError::LocalReceiver(port));
        }
        Ok(Self(port))
    }

    pub const fn get(self) -> u16 {
        self.0
    }
}

/// Rule F5: the addresses that may send to the alert address; any other is dropped before its request is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderList(Vec<Ipv4Addr>);

/// Why a list of addresses cannot be the sender list.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SenderError {
    #[error("Keep at least one address: with none, TradingView cannot send.")]
    Empty,
    #[error("The list holds at most {MAX_SENDERS} addresses.")]
    TooMany,
    #[error("\"{0}\" is not an IPv4 address such as 52.89.214.238 (TradingView sends from IPv4 only).")]
    NotIpv4(String),
    #[error("{0} cannot be a sender's address.")]
    NotUnicast(Ipv4Addr),
    #[error("{0} is in the list twice.")]
    Twice(Ipv4Addr),
}

impl SenderList {
    /// TradingView's four addresses (rule F5's default).
    pub fn tradingview() -> Self {
        Self(TRADINGVIEW_SENDERS.to_vec())
    }

    /// Reads the list in the order given; spaces around each address are dropped.
    pub fn parse<S: AsRef<str>>(texts: &[S]) -> Result<Self, SenderError> {
        if texts.is_empty() {
            return Err(SenderError::Empty);
        }
        if texts.len() > MAX_SENDERS {
            return Err(SenderError::TooMany);
        }
        let mut seen = HashSet::new();
        let mut addresses = Vec::with_capacity(texts.len());
        for text in texts {
            let text = text.as_ref().trim();
            let address: Ipv4Addr = text.parse().map_err(|_| SenderError::NotIpv4(text.to_owned()))?;
            if address.is_unspecified() || address.is_broadcast() || address.is_multicast() {
                return Err(SenderError::NotUnicast(address));
            }
            if !seen.insert(address) {
                return Err(SenderError::Twice(address));
            }
            addresses.push(address);
        }
        Ok(Self(addresses))
    }

    pub fn addresses(&self) -> &[Ipv4Addr] {
        &self.0
    }

    pub fn contains(&self, address: Ipv4Addr) -> bool {
        self.0.contains(&address)
    }

    /// Whether the list is TradingView's four, in any order.
    pub fn is_tradingview(&self) -> bool {
        self.0.len() == TRADINGVIEW_SENDERS.len() && TRADINGVIEW_SENDERS.iter().all(|a| self.0.contains(a))
    }
}

/// Whether TradingView publishes this address (the Setup tab's "Who" column).
pub fn is_tradingview_sender(address: Ipv4Addr) -> bool {
    TRADINGVIEW_SENDERS.contains(&address)
}

/// A certificate's validity (rule F8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CertificateLife {
    pub not_before: Timestamp,
    pub not_after: Timestamp,
}

/// The renewal window Let's Encrypt's renewal information (ARI, RFC 9773) suggests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenewalWindow {
    pub start: Timestamp,
    pub end: Timestamp,
}

impl CertificateLife {
    /// The certificate's whole life.
    pub fn length(&self) -> SignedDuration {
        self.not_after.duration_since(self.not_before)
    }

    /// Rule F8: the moment a third of its life is left.
    pub fn two_thirds(&self) -> Timestamp {
        self.not_before + self.length() * 2 / 3
    }

    /// Rule F8: when to renew: once a third of its life is left, or earlier when Let's Encrypt's renewal information
    /// asks (the middle of its suggested window).
    pub fn renew_from(&self, window: Option<RenewalWindow>) -> Timestamp {
        let own = self.two_thirds();
        match window {
            Some(w) if w.end > w.start => own.min(w.start + w.end.duration_since(w.start) / 2),
            Some(w) => own.min(w.start),
            None => own,
        }
    }

    /// Whole days left, rounded down; 0 once it has run out.
    pub fn days_left(&self, now: Timestamp) -> i64 {
        let left = self.not_after.duration_since(now);
        if left.is_negative() { 0 } else { left.as_secs() / 86_400 }
    }

    /// Whether it can be used at `now`.
    pub fn is_valid_at(&self, now: Timestamp) -> bool {
        self.not_before <= now && now < self.not_after
    }
}

/// Rule F8: when the next renewal may start: at `renew_from`, and never sooner than 6 hours after the last failure.
pub fn next_renewal_try(renew_from: Timestamp, last_failure: Option<Timestamp>) -> Timestamp {
    match last_failure {
        Some(failed_at) => renew_from.max(failed_at + RENEWAL_RETRY),
        None => renew_from,
    }
}

/// Rule F8: whether a failing renewal alerts now: fewer than 14 whole days left, and no such alert in the last day.
pub fn renewal_alert_due(life: &CertificateLife, now: Timestamp, last_alert: Option<Timestamp>) -> bool {
    life.days_left(now) < RENEWAL_ALERT_DAYS
        && last_alert.is_none_or(|at| now.duration_since(at) >= RENEWAL_ALERT_EVERY)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn f1_takes_a_name_under_the_owners_domain_in_lower_case() {
        let domain = AlertDomain::parse("  Alerts.YourDomain.Example. ").unwrap();
        assert_eq!(domain.as_str(), "alerts.yourdomain.example");
        assert_eq!(domain.alert_address("/hooks/tradingview"), "https://alerts.yourdomain.example/hooks/tradingview");
        assert!(AlertDomain::parse("a-1.b2.example").is_ok());
    }

    #[test]
    fn f1_refuses_what_is_not_a_domain_name() {
        assert_eq!(AlertDomain::parse(" "), Err(DomainError::Empty));
        assert_eq!(AlertDomain::parse("https://alerts.example"), Err(DomainError::NotAName));
        assert_eq!(AlertDomain::parse("alerts.example/hooks"), Err(DomainError::NotAName));
        assert_eq!(AlertDomain::parse("alerts.example:443"), Err(DomainError::NotAName));
        assert_eq!(AlertDomain::parse("203.0.113.24"), Err(DomainError::IpAddress));
        assert_eq!(AlertDomain::parse("1.2.3.999"), Err(DomainError::IpAddress));
        assert_eq!(AlertDomain::parse("localhost"), Err(DomainError::OneLabel));
        assert_eq!(AlertDomain::parse("-alerts.example"), Err(DomainError::BadLabel));
        assert_eq!(AlertDomain::parse("alerts..example"), Err(DomainError::BadLabel));
        assert_eq!(AlertDomain::parse("*.example.com"), Err(DomainError::BadLabel));
        assert_eq!(AlertDomain::parse("alérts.example"), Err(DomainError::BadLabel));
        assert_eq!(AlertDomain::parse(&format!("{}.example", "a".repeat(64))), Err(DomainError::BadLabel));
        assert_eq!(AlertDomain::parse(&format!("{}.example", ["a"; 125].join("."))), Err(DomainError::TooLong));
    }

    #[test]
    fn f3_takes_a_port_from_1024_to_65535_other_than_the_local_receivers() {
        assert_eq!(InternetPort::parse(8443, 8442).unwrap().get(), 8443);
        assert_eq!(InternetPort::parse(1024, 8442).unwrap().get(), 1024);
        assert_eq!(InternetPort::parse(65_535, 8442).unwrap().get(), 65_535);
        assert_eq!(InternetPort::parse(1023, 8442), Err(PortError::OutOfRange));
        assert_eq!(InternetPort::parse(65_536, 8442), Err(PortError::OutOfRange));
        assert_eq!(InternetPort::parse(-1, 8442), Err(PortError::OutOfRange));
        assert_eq!(InternetPort::parse(8442, 8442), Err(PortError::LocalReceiver(8442)));
        assert_eq!(
            PortError::LocalReceiver(8442).to_string(),
            "Port 8442 is the receiver for this PC's own tools; choose another port, such as 8443."
        );
        // A settings file from before the receiver moved keeps it on 8443: another port is suggested then.
        assert!(PortError::LocalReceiver(8443).to_string().ends_with("such as 9443."));
    }

    #[test]
    fn f5_starts_with_tradingviews_four_addresses() {
        let list = SenderList::tradingview();
        assert_eq!(list.addresses().len(), 4);
        assert!(list.is_tradingview());
        assert!(list.contains(Ipv4Addr::new(52, 32, 178, 7)));
        assert!(!list.contains(Ipv4Addr::new(203, 0, 113, 9)));
        assert!(is_tradingview_sender(Ipv4Addr::new(34, 212, 75, 30)));
    }

    #[test]
    fn f5_takes_ipv4_addresses_once_each_and_keeps_at_least_one() {
        let list = SenderList::parse(&[" 52.89.214.238", "198.51.100.7 "]).unwrap();
        assert_eq!(list.addresses(), &[Ipv4Addr::new(52, 89, 214, 238), Ipv4Addr::new(198, 51, 100, 7)]);
        assert!(!list.is_tradingview());
        let reordered: Vec<String> = TRADINGVIEW_SENDERS.iter().rev().map(ToString::to_string).collect();
        assert!(SenderList::parse(&reordered).unwrap().is_tradingview());
        assert_eq!(SenderList::parse::<&str>(&[]), Err(SenderError::Empty));
        assert_eq!(SenderList::parse(&["2001:db8::1"]), Err(SenderError::NotIpv4("2001:db8::1".to_owned())));
        assert_eq!(SenderList::parse(&["52.89.214"]), Err(SenderError::NotIpv4("52.89.214".to_owned())));
        assert_eq!(SenderList::parse(&["0.0.0.0"]), Err(SenderError::NotUnicast(Ipv4Addr::UNSPECIFIED)));
        assert_eq!(SenderList::parse(&["224.0.0.1"]), Err(SenderError::NotUnicast(Ipv4Addr::new(224, 0, 0, 1))));
        assert_eq!(
            SenderList::parse(&["52.89.214.238", "52.89.214.238"]),
            Err(SenderError::Twice(Ipv4Addr::new(52, 89, 214, 238)))
        );
        let many: Vec<String> = (1..=17).map(|n| format!("198.51.100.{n}")).collect();
        assert_eq!(SenderList::parse(&many), Err(SenderError::TooMany));
    }

    #[test]
    fn f8_renews_once_a_third_of_the_life_is_left() {
        // A 90-day certificate from 14 Dec 2026 16:12 IST: renewal from 13 Feb 2027 at the same time.
        let life = CertificateLife { not_before: at("2026-12-14T10:42:00Z"), not_after: at("2027-03-14T10:42:00Z") };
        assert_eq!(life.renew_from(None), at("2027-02-12T10:42:00Z"));
        // A 64-day certificate (Let's Encrypt from February 2027): after 42 days and 16 hours.
        let short = CertificateLife { not_before: at("2027-03-01T00:00:00Z"), not_after: at("2027-05-04T00:00:00Z") };
        assert_eq!(short.renew_from(None), at("2027-04-12T16:00:00Z"));
    }

    #[test]
    fn f8_renews_earlier_when_lets_encrypt_asks() {
        let life = CertificateLife { not_before: at("2026-12-14T10:42:00Z"), not_after: at("2027-03-14T10:42:00Z") };
        let early = RenewalWindow { start: at("2027-01-01T00:00:00Z"), end: at("2027-01-02T00:00:00Z") };
        assert_eq!(life.renew_from(Some(early)), at("2027-01-01T12:00:00Z"));
        let later = RenewalWindow { start: at("2027-02-20T00:00:00Z"), end: at("2027-02-22T00:00:00Z") };
        assert_eq!(life.renew_from(Some(later)), at("2027-02-12T10:42:00Z"));
        let instant = RenewalWindow { start: at("2027-01-05T00:00:00Z"), end: at("2027-01-05T00:00:00Z") };
        assert_eq!(life.renew_from(Some(instant)), at("2027-01-05T00:00:00Z"));
    }

    #[test]
    fn f8_retries_a_failed_renewal_after_6_hours() {
        let renew_from = at("2027-02-12T10:42:00Z");
        assert_eq!(next_renewal_try(renew_from, None), renew_from);
        assert_eq!(next_renewal_try(renew_from, Some(at("2027-02-12T10:43:00Z"))), at("2027-02-12T16:43:00Z"));
        // A failure long before the renewal time (an earlier certificate's) does not delay it.
        assert_eq!(next_renewal_try(renew_from, Some(at("2026-12-14T10:00:00Z"))), renew_from);
    }

    #[test]
    fn f8_alerts_once_a_day_when_fewer_than_14_days_are_left() {
        let life = CertificateLife { not_before: at("2026-12-14T10:42:00Z"), not_after: at("2027-03-14T10:42:00Z") };
        assert_eq!(life.days_left(at("2027-03-05T04:32:44Z")), 9);
        assert!(!renewal_alert_due(&life, at("2027-02-28T10:42:00Z"), None), "14 days left");
        assert!(renewal_alert_due(&life, at("2027-02-28T10:42:01Z"), None), "13 days and some left");
        let last = at("2027-03-05T04:32:44Z");
        assert!(!renewal_alert_due(&life, at("2027-03-06T04:32:43Z"), Some(last)));
        assert!(renewal_alert_due(&life, at("2027-03-06T04:32:44Z"), Some(last)));
        assert_eq!(life.days_left(at("2027-03-15T00:00:00Z")), 0);
        assert!(life.is_valid_at(at("2027-03-14T10:41:59Z")));
        assert!(!life.is_valid_at(at("2027-03-14T10:42:00Z")));
    }
}
