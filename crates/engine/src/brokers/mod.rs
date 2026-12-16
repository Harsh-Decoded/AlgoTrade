//! Adapters for the outside systems (addendum E "brokers"; standard 12.7): one adapter per system, behind the
//! engine's own types. XTS is the first provider, for Market Data (decision 0027) and for the client accounts'
//! Interactive API (decision 0028).

use std::fmt;
use std::net::IpAddr;

use serde::Serialize;
use thiserror::Error;
use url::{Host, Url};

pub mod paper;
pub mod xts;

/// A broker API provider, for Market Data (brief ALG-5 rule K1) and for client accounts (brief ALG-6 rule A3). XTS is
/// the first; more come later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Xts,
}

impl Provider {
    pub const fn as_str(self) -> &'static str {
        match self {
            Provider::Xts => "xts",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Provider::Xts => "XTS",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        (text == "xts").then_some(Provider::Xts)
    }
}

/// A provider's server address as the person types it, such as `https://xts.example.com` (rule K6). Encrypted
/// (https) always, except plain http to this computer itself (127.0.0.1), where the pretend XTS runs in development
/// and tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerAddress {
    url: Url,
}

/// Why a typed server address cannot be used. The words are shown next to the field.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ServerAddressError {
    #[error("Type the server address, such as https://xts.example.com.")]
    NotAnAddress,
    #[error("The address must start with https:// (plain http only for 127.0.0.1, this computer).")]
    NotEncrypted,
    #[error("Type only the server address, such as https://xts.example.com: the app adds the rest.")]
    HasMore,
}

impl ServerAddress {
    pub fn parse(text: &str) -> Result<Self, ServerAddressError> {
        let url = Url::parse(text.trim()).map_err(|_| ServerAddressError::NotAnAddress)?;
        let host = url.host().ok_or(ServerAddressError::NotAnAddress)?;
        match url.scheme() {
            "https" => {}
            "http" if is_this_computer(&host) => {}
            "http" => return Err(ServerAddressError::NotEncrypted),
            _ => return Err(ServerAddressError::NotAnAddress),
        }
        let has_more = !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some();
        if has_more {
            return Err(ServerAddressError::HasMore);
        }
        Ok(Self { url })
    }

    /// The address with `path` added, such as `https://xts.example.com/apibinarymarketdata/auth/login`.
    pub fn join(&self, path: &str) -> Url {
        let mut url = self.url.clone();
        url.set_path(path);
        url
    }

    pub fn is_encrypted(&self) -> bool {
        self.url.scheme() == "https"
    }

    /// Host and port, such as `xts.example.com:443`.
    pub fn host_and_port(&self) -> (String, u16) {
        let host = self.url.host_str().unwrap_or_default().trim_start_matches('[').trim_end_matches(']').to_owned();
        (host, self.url.port_or_known_default().unwrap_or(443))
    }
}

impl fmt::Display for ServerAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.url.as_str().trim_end_matches('/'))
    }
}

fn is_this_computer(host: &Host<&str>) -> bool {
    match host {
        Host::Ipv4(ip) => IpAddr::V4(*ip).is_loopback(),
        Host::Ipv6(ip) => IpAddr::V6(*ip).is_loopback(),
        Host::Domain(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn k6_an_https_address_is_accepted_and_shown_without_a_trailing_slash() {
        let address = ServerAddress::parse(" https://xts.example.com ").unwrap();
        assert_eq!(address.to_string(), "https://xts.example.com");
        assert!(address.is_encrypted());
        assert_eq!(address.host_and_port(), ("xts.example.com".to_owned(), 443));
        assert_eq!(
            address.join("/apibinarymarketdata/auth/login").as_str(),
            "https://xts.example.com/apibinarymarketdata/auth/login"
        );
        assert_eq!(ServerAddress::parse("https://xts.example.com:3000/").unwrap().host_and_port().1, 3000);
    }

    #[test]
    fn k6_plain_http_is_accepted_only_for_this_computer() {
        assert!(ServerAddress::parse("http://127.0.0.1:18080").is_ok());
        assert!(ServerAddress::parse("http://[::1]:18080").is_ok());
        assert_eq!(ServerAddress::parse("http://xts.example.com"), Err(ServerAddressError::NotEncrypted));
        assert_eq!(ServerAddress::parse("http://localhost:18080"), Err(ServerAddressError::NotEncrypted));
        assert_eq!(ServerAddress::parse("http://192.168.1.5"), Err(ServerAddressError::NotEncrypted));
    }

    #[test]
    fn k6_anything_but_a_plain_server_address_is_refused() {
        assert_eq!(ServerAddress::parse("xts.example.com"), Err(ServerAddressError::NotAnAddress));
        assert_eq!(ServerAddress::parse("ftp://xts.example.com"), Err(ServerAddressError::NotAnAddress));
        assert_eq!(
            ServerAddress::parse("https://xts.example.com/apibinarymarketdata"),
            Err(ServerAddressError::HasMore)
        );
        assert_eq!(ServerAddress::parse("https://user:pw@xts.example.com"), Err(ServerAddressError::HasMore));
        assert_eq!(ServerAddress::parse("https://xts.example.com/?a=1"), Err(ServerAddressError::HasMore));
    }
}
