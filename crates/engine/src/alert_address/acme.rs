//! Let's Encrypt (brief ALG-7 rules F4 and F8, Q-15): the account, the order with the TLS-ALPN-01 check (RFC 8737) and
//! Let's Encrypt's renewal information (ARI, RFC 9773), through instant-acme. Its calls go through this app's own HTTPS
//! client, so Let's Encrypt's certificate is checked against the computer's certificate store like every other HTTPS
//! call (platform::tls); plain HTTP is accepted only for a certificate authority on this computer (the pretend one of
//! the tests and of development).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use instant_acme::{
    Account, AccountCredentials, AuthorizationStatus, BodyWrapper, BytesResponse, CertificateIdentifier, ChallengeType,
    HttpClient, Identifier, NewAccount, NewOrder, OrderStatus, RetryPolicy,
};
use jiff::Timestamp;
use rcgen::{CertificateParams, CustomExtension, KeyPair};
use rustls::ClientConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::sign::CertifiedKey;
use serde_json::Value;

use domain::alert_address::{CertificateLife, RenewalWindow};

use crate::platform::config::{Secret, acme_directory_allowed};
use crate::signals::internet::Gate;

/// Rule F4: Let's Encrypt allows 5 failed checks an hour for one domain (its rate limits, read 2026-12-15), so a failed
/// first certificate is tried again only when the owner asks.
pub const FAILED_CHECKS_PER_HOUR: i64 = 5;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// How long Let's Encrypt's check and then the certificate may take (usually under a minute).
const ORDER_TIMEOUT: Duration = Duration::from_secs(180);
/// RFC 8555: the account named by the request is not known.
const ACCOUNT_DOES_NOT_EXIST: &str = "urn:ietf:params:acme:error:accountDoesNotExist";
/// RFC 9773: the certificate named in `replaces` was replaced already.
const ALREADY_REPLACED: &str = "urn:ietf:params:acme:error:alreadyReplaced";

/// Why a call to the certificate authority failed. The words are shown on the Setup tab.
#[derive(Debug, Clone, thiserror::Error)]
pub enum AcmeError {
    #[error("The certificate authority's address must start with https:// (http only on this computer): {0}")]
    BadDirectory(String),
    #[error("Could not reach Let's Encrypt from this PC ({0})")]
    Unreachable(String),
    #[error("Let's Encrypt refused: {0}")]
    Refused(String),
    /// The account is not known there (a certificate authority that was reset): a new one is made after the owner
    /// agrees again.
    #[error("Let's Encrypt does not know this app's account any more: {0}")]
    AccountGone(String),
    /// Rule F4: the check reached a verdict and failed; it counts against Let's Encrypt's 5 an hour.
    #[error("Let's Encrypt could not reach {domain}: \"{detail}\"")]
    CheckFailed { domain: String, detail: String },
    #[error("The certificate could not be used: {0}")]
    BadCertificate(String),
}

impl AcmeError {
    pub fn is_check_failure(&self) -> bool {
        matches!(self, AcmeError::CheckFailed { .. })
    }
}

impl From<instant_acme::Error> for AcmeError {
    fn from(e: instant_acme::Error) -> Self {
        match e {
            instant_acme::Error::Api(problem) if problem.r#type.as_deref() == Some(ACCOUNT_DOES_NOT_EXIST) => {
                AcmeError::AccountGone(problem_words(&problem))
            }
            instant_acme::Error::Api(problem) => AcmeError::Refused(problem_words(&problem)),
            instant_acme::Error::Timeout(_) => AcmeError::Unreachable("it did not finish within 3 minutes".to_owned()),
            instant_acme::Error::Other(inner) => AcmeError::Unreachable(innermost_words(inner.as_ref())),
            other => AcmeError::Refused(other.to_string()),
        }
    }
}

/// A certificate Let's Encrypt issued, with the private key made for it.
#[derive(Debug, Clone)]
pub struct Issued {
    pub chain_pem: String,
    pub key_pem: Secret,
    pub details: CertificateDetails,
}

/// What the Setup tab shows of a certificate, read from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateDetails {
    pub life: CertificateLife,
    /// Such as "Let's Encrypt" (the issuer's organisation).
    pub issuer: String,
}

/// The certificate authority: its directory and the HTTP client its calls go through.
#[derive(Debug, Clone)]
pub struct Acme {
    http: AcmeHttp,
    directory: String,
}

impl Acme {
    pub fn new(tls: &Arc<ClientConfig>, directory: &str) -> Result<Self, AcmeError> {
        if !acme_directory_allowed(directory) {
            return Err(AcmeError::BadDirectory(directory.to_owned()));
        }
        let encrypted = directory.starts_with("https://");
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured((**tls).clone())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            // Direct connections, like the XTS calls: a proxy is not supported yet (known issue K-16).
            .no_proxy()
            .https_only(encrypted)
            .build()
            .map_err(|e| AcmeError::Unreachable(describe(&e)))?;
        Ok(Self { http: AcmeHttp(client), directory: directory.to_owned() })
    }

    pub fn directory(&self) -> &str {
        &self.directory
    }

    /// Rule F4: the Subscriber Agreement's address, as the directory gives it.
    pub async fn terms_url(&self) -> Result<Option<String>, AcmeError> {
        let response =
            self.http.0.get(&self.directory).send().await.map_err(|e| AcmeError::Unreachable(describe(&e)))?;
        if !response.status().is_success() {
            return Err(AcmeError::Unreachable(format!("it answered {}", response.status())));
        }
        let directory: Value = response.json().await.map_err(|e| AcmeError::Unreachable(describe(&e)))?;
        Ok(directory.pointer("/meta/termsOfService").and_then(Value::as_str).map(str::to_owned))
    }

    /// Rule F4: makes the account once the owner has agreed to the Subscriber Agreement. No email (Let's Encrypt
    /// sends no expiry emails since 2025; the app's own renewal alerts take their place).
    pub async fn create_account(&self) -> Result<(Account, AccountCredentials), AcmeError> {
        let new = NewAccount { contact: &[], terms_of_service_agreed: true, only_return_existing: false };
        let builder = Account::builder_with_http(Box::new(self.http.clone()));
        Ok(builder.create(&new, self.directory.clone(), None).await?)
    }

    pub async fn restore_account(&self, credentials: AccountCredentials) -> Result<Account, AcmeError> {
        let builder = Account::builder_with_http(Box::new(self.http.clone()));
        Ok(builder.from_credentials(credentials).await?)
    }

    /// Orders a certificate for `domain`: answers Let's Encrypt's check through the gate, then fetches the
    /// certificate. A renewal names the certificate it replaces (rule F8: such renewals are clear of the rate limits).
    pub async fn order(
        &self,
        account: &Account,
        domain: &str,
        gate: &Gate,
        replaces: Option<&str>,
    ) -> Result<Issued, AcmeError> {
        let identifiers = [Identifier::Dns(domain.to_owned())];
        let replaced = replaces.map(leaf).transpose()?;
        let replaced_id = replaced.as_ref().and_then(|der| CertificateIdentifier::try_from(der).ok());
        let mut order = match replaced_id {
            Some(id) => match account.new_order(&NewOrder::new(&identifiers).replaces(id)).await {
                Err(instant_acme::Error::Unsupported(_)) => account.new_order(&NewOrder::new(&identifiers)).await?,
                // The certificate was replaced already (a renewal whose certificate could not be kept): order anew.
                Err(instant_acme::Error::Api(problem)) if problem.r#type.as_deref() == Some(ALREADY_REPLACED) => {
                    tracing::warn!(
                        event = "certificate.already_replaced",
                        domain,
                        "Let's Encrypt says the certificate was replaced already; ordering without naming it"
                    );
                    account.new_order(&NewOrder::new(&identifiers)).await?
                }
                other => other?,
            },
            None => account.new_order(&NewOrder::new(&identifiers)).await?,
        };
        let _check = CheckOpen(gate);
        let mut authorizations = order.authorizations();
        while let Some(authorization) = authorizations.next().await {
            let mut authorization = authorization?;
            match authorization.status {
                AuthorizationStatus::Pending => {}
                AuthorizationStatus::Valid => continue,
                status => return Err(AcmeError::Refused(format!("the domain's authorisation is {status:?}"))),
            }
            let mut challenge = authorization
                .challenge(ChallengeType::TlsAlpn01)
                .ok_or_else(|| AcmeError::Refused("it offered no TLS-ALPN-01 check".to_owned()))?;
            let key = check_certificate(domain, challenge.key_authorization().digest().as_ref())?;
            gate.open_check(domain, key).map_err(|e| AcmeError::BadCertificate(e.to_string()))?;
            challenge.set_ready().await?;
        }
        let policy = RetryPolicy::default().timeout(ORDER_TIMEOUT);
        let status = order.poll_ready(&policy).await;
        match status {
            Ok(OrderStatus::Ready) => {}
            Ok(_) | Err(instant_acme::Error::Api(_)) => {
                return Err(check_failure(&mut order, domain, status.err()).await);
            }
            Err(e) => return Err(e.into()),
        }
        let key_pem = Secret::new(order.finalize().await?);
        let chain_pem = order.poll_certificate(&policy).await?;
        let details = read_certificate(&chain_pem)?;
        Ok(Issued { chain_pem, key_pem, details })
    }

    /// Rule F8: Let's Encrypt's suggested renewal window for a certificate, and when to ask again; `None` when the
    /// certificate authority gives no renewal information.
    pub async fn renewal_window(
        &self,
        account: &Account,
        chain_pem: &str,
    ) -> Result<Option<(RenewalWindow, Duration)>, AcmeError> {
        let der = leaf(chain_pem)?;
        let id = CertificateIdentifier::try_from(&der).map_err(AcmeError::BadCertificate)?;
        match account.renewal_info(&id).await {
            Ok((info, ask_again)) => {
                let window = RenewalWindow {
                    start: timestamp(info.suggested_window.start.unix_timestamp())?,
                    end: timestamp(info.suggested_window.end.unix_timestamp())?,
                };
                Ok(Some((window, ask_again)))
            }
            Err(instant_acme::Error::Unsupported(_)) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}

/// Closes Let's Encrypt's way through the gate when the order ends, however it ends (also when it is cancelled).
struct CheckOpen<'a>(&'a Gate);

impl Drop for CheckOpen<'_> {
    fn drop(&mut self) {
        self.0.close_check();
    }
}

/// The order did not become ready: Let's Encrypt's check failed, and the challenge says why.
async fn check_failure(order: &mut instant_acme::Order, domain: &str, error: Option<instant_acme::Error>) -> AcmeError {
    let mut detail = match &error {
        Some(instant_acme::Error::Api(problem)) => Some(problem_words(problem)),
        _ => None,
    };
    let mut authorizations = order.authorizations();
    while let Some(Ok(authorization)) = authorizations.next().await {
        let problem = authorization
            .challenges
            .iter()
            .find(|c| c.r#type == ChallengeType::TlsAlpn01)
            .and_then(|c| c.error.as_ref());
        if let Some(problem) = problem {
            detail = Some(problem_words(problem));
        }
    }
    let detail = detail.unwrap_or_else(|| "the check failed".to_owned());
    AcmeError::CheckFailed { domain: domain.to_owned(), detail }
}

fn problem_words(problem: &instant_acme::Problem) -> String {
    problem.detail.clone().or_else(|| problem.r#type.clone()).unwrap_or_else(|| "no reason given".to_owned())
}

/// RFC 8737: the certificate that answers the check carries the key authorisation's digest.
fn check_certificate(domain: &str, digest: &[u8]) -> Result<Arc<CertifiedKey>, AcmeError> {
    let bad = |e: rcgen::Error| AcmeError::BadCertificate(e.to_string());
    let key = KeyPair::generate().map_err(bad)?;
    let mut params = CertificateParams::new(vec![domain.to_owned()]).map_err(bad)?;
    params.custom_extensions = vec![CustomExtension::new_acme_identifier(digest)];
    let certificate = params.self_signed(&key).map_err(bad)?;
    let der = PrivateKeyDer::Pkcs8(key.serialize_der().into());
    let signer =
        rustls::crypto::ring::sign::any_supported_type(&der).map_err(|e| AcmeError::BadCertificate(e.to_string()))?;
    Ok(Arc::new(CertifiedKey::new(vec![certificate.der().clone()], signer)))
}

/// The certificate and its private key, ready for the listener; refused when the key is not the certificate's.
pub fn certified_key(chain_pem: &str, key_pem: &Secret) -> Result<Arc<CertifiedKey>, AcmeError> {
    let bad = |e: &dyn std::fmt::Display| AcmeError::BadCertificate(e.to_string());
    let chain =
        CertificateDer::pem_slice_iter(chain_pem.as_bytes()).collect::<Result<Vec<_>, _>>().map_err(|e| bad(&e))?;
    if chain.is_empty() {
        return Err(AcmeError::BadCertificate("no certificate in the chain".to_owned()));
    }
    let key = PrivateKeyDer::from_pem_slice(key_pem.expose().as_bytes()).map_err(|e| bad(&e))?;
    let signer = rustls::crypto::ring::sign::any_supported_type(&key).map_err(|e| bad(&e))?;
    let certified = CertifiedKey::new(chain, signer);
    certified.keys_match().map_err(|e| bad(&e))?;
    Ok(Arc::new(certified))
}

/// The validity and issuer of a chain's first certificate.
pub fn read_certificate(chain_pem: &str) -> Result<CertificateDetails, AcmeError> {
    let der = leaf(chain_pem)?;
    let (_, certificate) =
        x509_parser::parse_x509_certificate(der.as_ref()).map_err(|e| AcmeError::BadCertificate(e.to_string()))?;
    let validity = certificate.validity();
    let life = CertificateLife {
        not_before: timestamp(validity.not_before.timestamp())?,
        not_after: timestamp(validity.not_after.timestamp())?,
    };
    let issuer = certificate.issuer();
    let name = issuer
        .iter_organization()
        .chain(issuer.iter_common_name())
        .find_map(|attribute| attribute.as_str().ok())
        .unwrap_or("unknown")
        .to_owned();
    Ok(CertificateDetails { life, issuer: name })
}

fn leaf(chain_pem: &str) -> Result<CertificateDer<'static>, AcmeError> {
    CertificateDer::pem_slice_iter(chain_pem.as_bytes())
        .next()
        .ok_or_else(|| AcmeError::BadCertificate("no certificate in the chain".to_owned()))?
        .map_err(|e| AcmeError::BadCertificate(e.to_string()))
}

fn timestamp(unix_seconds: i64) -> Result<Timestamp, AcmeError> {
    Timestamp::from_second(unix_seconds).map_err(|e| AcmeError::BadCertificate(e.to_string()))
}

/// The cause chain of an error, as one line.
/// The innermost cause in a few words for the Setup tab, such as "connection refused", as the XTS adapter words its own
/// (standard 9.10: no addresses or system error numbers on screen); the whole chain goes to the log where the request
/// failed.
fn innermost_words(e: &(dyn std::error::Error + 'static)) -> String {
    let mut innermost = e;
    while let Some(source) = innermost.source() {
        innermost = source;
    }
    let text = innermost.to_string();
    let text = match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => &text[..at],
        _ => text.as_str(),
    };
    let mut chars = text.chars();
    chars.next().map(|first| first.to_lowercase().chain(chars).collect()).unwrap_or_default()
}

/// The whole cause chain, for the log.
fn describe(e: &(dyn std::error::Error + 'static)) -> String {
    let mut words = e.to_string();
    let mut source = e.source();
    while let Some(cause) = source {
        let text = cause.to_string();
        if !words.contains(&text) {
            words.push_str(": ");
            words.push_str(&text);
        }
        source = cause.source();
    }
    words
}

/// instant-acme's HTTP calls, through reqwest with this app's TLS settings.
#[derive(Debug, Clone)]
struct AcmeHttp(reqwest::Client);

impl HttpClient for AcmeHttp {
    fn request(
        &self,
        request: axum::http::Request<BodyWrapper<Bytes>>,
    ) -> Pin<Box<dyn Future<Output = Result<BytesResponse, instant_acme::Error>> + Send>> {
        let client = self.0.clone();
        Box::pin(async move {
            let (parts, body) = request.into_parts();
            let request = axum::http::Request::from_parts(parts, reqwest::Body::wrap(body));
            let request = reqwest::Request::try_from(request).map_err(|e| instant_acme::Error::Other(Box::new(e)))?;
            let response = client.execute(request).await.map_err(|e| {
                tracing::warn!(event = "certificate.request_failed", error = %describe(&e), "Let's Encrypt could not be reached");
                instant_acme::Error::Other(Box::new(e))
            })?;
            Ok(BytesResponse::from(axum::http::Response::from(response)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::alert_address::LETS_ENCRYPT_DIRECTORY;

    fn tls() -> Arc<ClientConfig> {
        crate::platform::tls::client_config().unwrap()
    }

    #[test]
    fn f8_an_unreachable_authority_is_said_in_a_few_words_without_the_address_or_error_number() {
        #[derive(Debug, thiserror::Error)]
        #[error("error sending request for url (http://127.0.0.1:14000/directory)")]
        struct Outer(#[source] std::io::Error);
        // Linux's words for a refused connection, written out: on Windows, system error 111 is another error.
        let refused = Outer(std::io::Error::other("Connection refused (os error 111)"));
        let words = AcmeError::from(instant_acme::Error::Other(Box::new(refused))).to_string();
        assert_eq!(words, "Could not reach Let's Encrypt from this PC (connection refused)");
        let timed_out = Outer(std::io::Error::new(std::io::ErrorKind::TimedOut, "connection timed out"));
        assert_eq!(innermost_words(&timed_out), "connection timed out");
    }

    #[test]
    fn takes_https_or_plain_http_on_this_computer_only() {
        assert!(Acme::new(&tls(), LETS_ENCRYPT_DIRECTORY).is_ok());
        assert!(Acme::new(&tls(), "http://127.0.0.1:14000/directory").is_ok());
        assert!(matches!(Acme::new(&tls(), "http://acme.example/directory"), Err(AcmeError::BadDirectory(_))));
        assert!(matches!(Acme::new(&tls(), "not a url"), Err(AcmeError::BadDirectory(_))));
    }

    #[test]
    fn reads_the_validity_and_issuer_and_pairs_the_key() {
        let issuer_key = KeyPair::generate().unwrap();
        let mut issuer_params = CertificateParams::new(Vec::<String>::new()).unwrap();
        issuer_params.distinguished_name.push(rcgen::DnType::OrganizationName, "Pretend CA");
        issuer_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let issuer = rcgen::Issuer::new(issuer_params, issuer_key);
        let key = KeyPair::generate().unwrap();
        let mut params = CertificateParams::new(vec!["alerts.yourdomain.example".to_owned()]).unwrap();
        params.not_before = rcgen::date_time_ymd(2026, 12, 14);
        params.not_after = rcgen::date_time_ymd(2027, 3, 14);
        let certificate = params.signed_by(&key, &issuer).unwrap();
        let details = read_certificate(&certificate.pem()).unwrap();
        assert_eq!(details.issuer, "Pretend CA");
        assert_eq!(details.life.not_before, "2026-12-14T00:00:00Z".parse::<Timestamp>().unwrap());
        assert_eq!(details.life.not_after, "2027-03-14T00:00:00Z".parse::<Timestamp>().unwrap());
        assert!(certified_key(&certificate.pem(), &Secret::new(key.serialize_pem())).is_ok());
        let other = KeyPair::generate().unwrap();
        assert!(certified_key(&certificate.pem(), &Secret::new(other.serialize_pem())).is_err(), "not its key");
        assert!(read_certificate("no certificate").is_err());
    }

    #[test]
    fn the_check_certificate_carries_the_digest() {
        let digest = [7u8; 32];
        let key = check_certificate("alerts.yourdomain.example", &digest).unwrap();
        let der = key.end_entity_cert().unwrap();
        let (_, certificate) = x509_parser::parse_x509_certificate(der.as_ref()).unwrap();
        let acme_identifier = x509_parser::oid_registry::Oid::from(&[1, 3, 6, 1, 5, 5, 7, 1, 31]).unwrap();
        let extension = certificate.extensions().iter().find(|e| e.oid == acme_identifier).expect("acmeIdentifier");
        assert!(extension.critical);
        // DER: OCTET STRING of 32 bytes.
        assert_eq!(&extension.value[..2], &[0x04, 32]);
        assert_eq!(&extension.value[2..], &digest);
    }
}
