//! The TLS-ALPN-01 check (RFC 8737) as Let's Encrypt makes it: a TLS connection to the address the domain points to,
//! with the domain as the server name and "acme-tls/1" as the only protocol, then a look at the certificate that
//! answered. The problem words follow Let's Encrypt's, so the app shows what the owner would see with the real one.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls13_signature_with_raw_key};
use rustls::pki_types::{CertificateDer, ServerName, SubjectPublicKeyInfoDer, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use x509_parser::extensions::{GeneralName, ParsedExtension};
use x509_parser::oid_registry::Oid;

const ACME_TLS_ALPN: &[u8] = b"acme-tls/1";
/// How long the connection and then the handshake may take.
const STEP_TIME: Duration = Duration::from_secs(5);
/// id-pe-acmeIdentifier (RFC 8737 section 6.1).
const ACME_IDENTIFIER: &[u64] = &[1, 3, 6, 1, 5, 5, 7, 1, 31];
/// DER OCTET STRING of 32 bytes: the start of the extension's value.
const DIGEST_PREFIX: [u8; 2] = [0x04, 32];

/// Why a check failed: the ACME problem type (without its "urn:ietf:params:acme:error:" start) and the detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failed {
    pub kind: &'static str,
    pub detail: String,
}

impl Failed {
    fn new(kind: &'static str, detail: String) -> Self {
        Self { kind, detail }
    }
}

/// Connects to `target` for `domain` and checks that the answer carries `digest`, the SHA-256 of the key authorisation.
pub(crate) async fn check(target: SocketAddr, domain: &str, digest: &[u8]) -> Result<(), Failed> {
    let ip = target.ip();
    let stream = match tokio::time::timeout(STEP_TIME, TcpStream::connect(target)).await {
        Err(_) => {
            return Err(Failed::new("connection", format!("{ip}: Timeout during connect (likely firewall problem)")));
        }
        Ok(Err(e)) if e.kind() == io::ErrorKind::ConnectionRefused => {
            return Err(Failed::new("connection", format!("{ip}: Connection refused")));
        }
        Ok(Err(e)) => return Err(Failed::new("connection", format!("{ip}: Error getting validation data: {e}"))),
        Ok(Ok(stream)) => stream,
    };
    let name = ServerName::try_from(domain.to_owned()).map_err(|e| Failed::new("malformed", e.to_string()))?;
    let connector = TlsConnector::from(Arc::new(client_config()?));
    let tls = match tokio::time::timeout(STEP_TIME, connector.connect(name, stream)).await {
        Err(_) => {
            return Err(Failed::new(
                "connection",
                format!("{ip}: Timeout after connect (your server may be slow or overloaded)"),
            ));
        }
        Ok(Err(e)) => return Err(Failed::new("tls", format!("{ip}: Error getting validation data: {e}"))),
        Ok(Ok(tls)) => tls,
    };
    let (_, connection) = tls.get_ref();
    if connection.alpn_protocol() != Some(ACME_TLS_ALPN) {
        return Err(Failed::new(
            "unauthorized",
            "Cannot negotiate ALPN protocol \"acme-tls/1\" for tls-alpn-01 challenge".to_owned(),
        ));
    }
    let leaf = connection
        .peer_certificates()
        .and_then(|chain| chain.first())
        .ok_or_else(|| Failed::new("unauthorized", format!("{ip}: No certificate received")))?;
    look_at_certificate(leaf.as_ref(), domain, target, digest)
}

/// RFC 8737 section 3: one name, the domain, and the critical acmeIdentifier extension holding the digest.
fn look_at_certificate(der: &[u8], domain: &str, target: SocketAddr, digest: &[u8]) -> Result<(), Failed> {
    let incorrect = |what: String| {
        Failed::new("unauthorized", format!("Incorrect validation certificate for tls-alpn-01 challenge. {what}"))
    };
    let (_, certificate) =
        x509_parser::parse_x509_certificate(der).map_err(|e| incorrect(format!("Unreadable certificate: {e}")))?;
    let names: Vec<String> = certificate
        .iter_extensions()
        .filter_map(|extension| match extension.parsed_extension() {
            ParsedExtension::SubjectAlternativeName(names) => Some(names.general_names.iter()),
            _ => None,
        })
        .flatten()
        .map(|name| match name {
            GeneralName::DNSName(dns) => (*dns).to_owned(),
            other => format!("{other:?}"),
        })
        .collect();
    if names != [domain] {
        return Err(incorrect(format!(
            "Requested {domain} from {target}. Received certificate containing '{}'",
            names.join(", ")
        )));
    }
    let oid = Oid::from(ACME_IDENTIFIER).map_err(|_| incorrect("Bad identifier".to_owned()))?;
    let extension = certificate
        .extensions()
        .iter()
        .find(|extension| extension.oid == oid)
        .ok_or_else(|| incorrect("Missing acmeValidationV1 extension.".to_owned()))?;
    if !extension.critical {
        return Err(incorrect("acmeValidationV1 extension not critical.".to_owned()));
    }
    let expected = [DIGEST_PREFIX.as_slice(), digest].concat();
    if extension.value != expected.as_slice() {
        return Err(incorrect("Invalid acmeValidationV1 extension value.".to_owned()));
    }
    Ok(())
}

fn client_config() -> Result<ClientConfig, Failed> {
    // ring is the crypto provider everywhere in this workspace (known issue K-17).
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    // TLS 1.3 only: its handshake signature is checked with the certificate's key alone (see below).
    let mut config = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| Failed::new("serverInternal", e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnswerCertificate(provider)))
        .with_no_client_auth();
    config.alpn_protocols = vec![ACME_TLS_ALPN.to_vec()];
    Ok(config)
}

/// RFC 8737: the answer is a self-signed certificate made for the check, so no chain is checked; what it holds is
/// looked at after the handshake. The handshake's own signature is still checked, with the key read from the
/// certificate here: the usual certificate parser refuses the critical acmeIdentifier extension the answer must carry.
#[derive(Debug)]
struct AnswerCertificate(Arc<CryptoProvider>);

impl ServerCertVerifier for AnswerCertificate {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("the pretend check speaks TLS 1.3 only".to_owned()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let (_, certificate) = x509_parser::parse_x509_certificate(cert.as_ref())
            .map_err(|e| rustls::Error::General(format!("unreadable certificate: {e}")))?;
        let key = SubjectPublicKeyInfoDer::from(certificate.public_key().raw);
        verify_tls13_signature_with_raw_key(message, &key, dss, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcgen::{CertificateParams, CustomExtension, KeyPair};
    use rustls::ServerConfig;
    use rustls::pki_types::PrivateKeyDer;
    use rustls::sign::{CertifiedKey, SingleCertAndKey};
    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;

    const DOMAIN: &str = "alerts.yourdomain.example";
    const DIGEST: [u8; 32] = [7; 32];

    fn target() -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], 8443))
    }

    /// An answer certificate as RFC 8737 says (and as the app makes it): the domain, and the digest in the critical
    /// acmeIdentifier extension; `change` alters it.
    fn answer(change: impl FnOnce(&mut CertificateParams)) -> (Vec<u8>, KeyPair) {
        let key = KeyPair::generate().unwrap();
        let mut params = CertificateParams::new(vec![DOMAIN.to_owned()]).unwrap();
        params.custom_extensions = vec![CustomExtension::new_acme_identifier(&DIGEST)];
        change(&mut params);
        (params.self_signed(&key).unwrap().der().to_vec(), key)
    }

    fn detail(result: Result<(), Failed>) -> String {
        result.expect_err("the check fails").detail
    }

    #[test]
    fn takes_the_answer_rfc_8737_describes() {
        let (der, _) = answer(|_| {});
        assert_eq!(look_at_certificate(&der, DOMAIN, target(), &DIGEST), Ok(()));
    }

    #[test]
    fn refuses_another_digest_another_name_a_missing_or_non_critical_extension() {
        let (der, _) = answer(|_| {});
        assert!(
            detail(look_at_certificate(&der, DOMAIN, target(), &[8; 32]))
                .ends_with("Invalid acmeValidationV1 extension value.")
        );
        let (other, _) = answer(|params| {
            params.subject_alt_names = vec![rcgen::SanType::DnsName("other.example".try_into().unwrap())]
        });
        assert!(
            detail(look_at_certificate(&other, DOMAIN, target(), &DIGEST))
                .ends_with("Received certificate containing 'other.example'")
        );
        let (missing, _) = answer(|params| params.custom_extensions.clear());
        assert!(
            detail(look_at_certificate(&missing, DOMAIN, target(), &DIGEST))
                .ends_with("Missing acmeValidationV1 extension.")
        );
        let (plain, _) = answer(|params| params.custom_extensions[0].set_criticality(false));
        assert!(
            detail(look_at_certificate(&plain, DOMAIN, target(), &DIGEST))
                .ends_with("acmeValidationV1 extension not critical.")
        );
    }

    /// The handshake reads a certificate whose critical extension the usual certificate parser refuses (found when
    /// the engine's tests first ran the whole check, 2026-12-15).
    #[tokio::test]
    async fn checks_an_answer_over_tls_with_its_critical_extension() {
        let (der, key) = answer(|_| {});
        // ring is the crypto provider everywhere in this workspace (known issue K-17).
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        // As the engine answers: its own certificate and key, which the usual certificate parser is never asked about.
        let signer = provider.key_provider.load_private_key(PrivateKeyDer::Pkcs8(key.serialize_der().into())).unwrap();
        let answer = SingleCertAndKey::from(CertifiedKey::new(vec![der.into()], signer));
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(answer));
        config.alpn_protocols = vec![ACME_TLS_ALPN.to_vec()];
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let _ = acceptor.accept(stream).await;
        });
        assert_eq!(check(address, DOMAIN, &DIGEST).await, Ok(()));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn says_connection_refused_as_lets_encrypt_does() {
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let failed = check(free, DOMAIN, &DIGEST).await.expect_err("nothing listens");
        assert_eq!((failed.kind, failed.detail.as_str()), ("connection", "127.0.0.1: Connection refused"));
    }
}
