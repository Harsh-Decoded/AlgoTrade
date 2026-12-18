//! Adapters for the outside systems (addendum E "brokers"; standard 12.7): one adapter per system, behind the
//! engine's own types. XTS is the first provider, for Market Data (decision 0027) and for the client accounts'
//! Interactive API (decision 0028).

use std::fmt;

use serde::Serialize;
use thiserror::Error;
use url::Url;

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

/// A provider's server address as the person types it, such as `https://xts.example.com` (rule K6), used as typed
/// (decision 0040, brief ALG-11 rule H1): https:// is encrypted, the certificate always checked; http:// is plain HTTP
/// and a plain WebSocket for the price stream, on any server, and the screens mark it "Not encrypted" (rule H4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerAddress {
    url: Url,
}

/// Why a typed server address cannot be used. The words are shown next to the field.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ServerAddressError {
    #[error("Type the server address, such as https://xts.example.com.")]
    NotAnAddress,
    #[error("Type only the server address, such as https://xts.example.com: the app adds the rest.")]
    HasMore,
}

impl ServerAddress {
    pub fn parse(text: &str) -> Result<Self, ServerAddressError> {
        let url = Url::parse(text.trim()).map_err(|_| ServerAddressError::NotAnAddress)?;
        if url.host().is_none() || !matches!(url.scheme(), "https" | "http") {
            return Err(ServerAddressError::NotAnAddress);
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

    /// The host, with the port when one was typed, such as `xts.example.com` or `127.0.0.1:18080`: safe to log and show.
    pub fn describe(&self) -> String {
        let host = self.url.host_str().unwrap_or_default();
        match self.url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        }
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

/// The API version a client account's login sends, as the broker names it, such as `interactive_1.0.1` for XTS's host
/// lookup (brief ALG-12 rules V1 and V5; decision 0041). Typed on the account's form beside its server, so a broker's
/// upgrade needs no new release; an empty field means none is sent (V4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiVersion(String);

/// Rule V5's words, shown under the field.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("Use only letters, digits, dots, underscores and hyphens, such as interactive_1.0.1.")]
pub struct ApiVersionError;

impl ApiVersion {
    /// The most characters a version name may have (V5; the database checks it too).
    pub const MAX_CHARS: usize = 40;

    /// The typed field without the spaces at either end: `None` when it is empty (V4); refused when it has anything
    /// but letters, digits, dots, underscores and hyphens, or more than 40 of them (V5).
    pub fn parse(text: &str) -> Result<Option<Self>, ApiVersionError> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
        if text.chars().count() > Self::MAX_CHARS || !text.chars().all(allowed) {
            return Err(ApiVersionError);
        }
        Ok(Some(Self(text.to_owned())))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ApiVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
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
    fn w11_the_server_is_described_by_its_host_and_a_typed_port() {
        assert_eq!(ServerAddress::parse("https://xts.example.com").unwrap().describe(), "xts.example.com");
        assert_eq!(ServerAddress::parse("https://xts.example.com:443").unwrap().describe(), "xts.example.com");
        assert_eq!(ServerAddress::parse("http://127.0.0.1:18080").unwrap().describe(), "127.0.0.1:18080");
        assert_eq!(ServerAddress::parse("http://[::1]:18080").unwrap().describe(), "[::1]:18080");
    }

    #[test]
    fn h1_plain_http_is_accepted_on_any_server_and_used_as_typed() {
        for (typed, shown, host_and_port) in [
            ("http://203.0.113.25:3000", "http://203.0.113.25:3000", ("203.0.113.25", 3000)),
            (" http://xts.example.com/ ", "http://xts.example.com", ("xts.example.com", 80)),
            ("http://localhost:18080", "http://localhost:18080", ("localhost", 18080)),
            ("http://192.168.1.5", "http://192.168.1.5", ("192.168.1.5", 80)),
            ("http://127.0.0.1:18080", "http://127.0.0.1:18080", ("127.0.0.1", 18080)),
            ("http://[::1]:18080", "http://[::1]:18080", ("::1", 18080)),
        ] {
            let address = ServerAddress::parse(typed).unwrap();
            assert!(!address.is_encrypted(), "{typed}");
            assert_eq!(address.to_string(), shown);
            assert_eq!(address.host_and_port(), (host_and_port.0.to_owned(), host_and_port.1), "{typed}");
        }
        assert_eq!(
            ServerAddress::parse("http://203.0.113.25:3000").unwrap().join("/apibinarymarketdata/auth/login").as_str(),
            "http://203.0.113.25:3000/apibinarymarketdata/auth/login"
        );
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
        assert_eq!(ServerAddress::parse("ws://xts.example.com"), Err(ServerAddressError::NotAnAddress));
        assert_eq!(ServerAddress::parse("http://"), Err(ServerAddressError::NotAnAddress));
        assert_eq!(ServerAddress::parse("http://203.0.113.25:3000/interactive"), Err(ServerAddressError::HasMore));
        assert_eq!(ServerAddress::parse("http://user@203.0.113.25:3000"), Err(ServerAddressError::HasMore));
        assert_eq!(ServerAddress::parse("http://203.0.113.25:3000/#x"), Err(ServerAddressError::HasMore));
    }

    #[test]
    fn v4_v5_an_api_version_is_kept_as_typed_and_an_empty_field_sends_none() {
        for (typed, kept) in [
            ("interactive_1.0.1", "interactive_1.0.1"),
            ("  interactive_1.0.3 ", "interactive_1.0.3"),
            ("XTS-2.0", "XTS-2.0"),
            ("v2", "v2"),
        ] {
            assert_eq!(ApiVersion::parse(typed).unwrap().unwrap().as_str(), kept, "{typed:?}");
        }
        assert_eq!(ApiVersion::parse(&"v".repeat(40)).unwrap().unwrap().to_string().len(), 40);
        assert_eq!(ApiVersion::parse(""), Ok(None));
        assert_eq!(ApiVersion::parse("   "), Ok(None));
    }

    #[test]
    fn v5_anything_but_letters_digits_dots_underscores_and_hyphens_is_refused() {
        for typed in ["interactive 1.0.1", "interactive/1.0.1", "1.0.1;", "versión_1", "a\tb", "\"x\""] {
            assert_eq!(ApiVersion::parse(typed), Err(ApiVersionError), "{typed:?}");
        }
        assert_eq!(ApiVersion::parse(&"v".repeat(41)), Err(ApiVersionError));
        assert_eq!(
            ApiVersionError.to_string(),
            "Use only letters, digits, dots, underscores and hyphens, such as interactive_1.0.1."
        );
    }
}
