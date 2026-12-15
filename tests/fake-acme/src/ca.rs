//! The pretend certificate authority's own certificate, made at start, and the certificates it signs.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::Timestamp;
use rcgen::{
    BasicConstraints, CertificateParams, CertificateSigningRequestParams, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose, SanType, SerialNumber,
};
use rustls::pki_types::CertificateSigningRequestDer;
use x509_parser::extensions::ParsedExtension;

/// The issuer's organisation, as the app shows it ("Let's Encrypt" for the real one).
pub const ORGANISATION: &str = "Pretend CA";
const COMMON_NAME: &str = "Pretend E1";

pub(crate) struct Ca {
    issuer: Issuer<'static, KeyPair>,
    pem: String,
    next_serial: u64,
}

/// A certificate the pretend certificate authority signed.
pub(crate) struct Signed {
    /// The certificate, then the pretend certificate authority's own, as Let's Encrypt serves a chain.
    pub chain_pem: String,
    /// The certificate's identifier in renewal information (RFC 9773: key identifier and serial number).
    pub id: String,
}

impl Ca {
    pub(crate) fn new() -> Result<Self, rcgen::Error> {
        let key = KeyPair::generate()?;
        let mut params = CertificateParams::new(Vec::<String>::new())?;
        params.distinguished_name = DistinguishedName::new();
        params.distinguished_name.push(DnType::OrganizationName, ORGANISATION);
        params.distinguished_name.push(DnType::CommonName, COMMON_NAME);
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages =
            vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign, KeyUsagePurpose::DigitalSignature];
        let pem = params.self_signed(&key)?.pem();
        Ok(Self { issuer: Issuer::new(params, key), pem, next_serial: 1 })
    }

    pub(crate) fn pem(&self) -> &str {
        &self.pem
    }

    /// Signs a certificate signing request for `domain`, valid from `not_before` to `not_after`. Like Let's Encrypt,
    /// it refuses a request that names anything but the order's domain. The error is the problem's detail.
    pub(crate) fn sign(
        &mut self,
        csr_der: &[u8],
        domain: &str,
        not_before: Timestamp,
        not_after: Timestamp,
    ) -> Result<Signed, String> {
        let mut request = CertificateSigningRequestParams::from_der(&CertificateSigningRequestDer::from(csr_der))
            .map_err(|e| format!("Error parsing certificate request: {e}"))?;
        let asks_for_domain =
            matches!(request.params.subject_alt_names.as_slice(), [SanType::DnsName(name)] if name.as_str() == domain);
        if !asks_for_domain {
            return Err("CSR does not specify same identifiers as Order".to_owned());
        }
        let serial = self.next_serial;
        self.next_serial += 1;
        let params = &mut request.params;
        // A leading 1 keeps the number positive whatever the counter's first byte is.
        params.serial_number = Some(SerialNumber::from_slice(&[[1u8].as_slice(), &serial.to_be_bytes()].concat()));
        params.not_before = offset_time(not_before)?;
        params.not_after = offset_time(not_after)?;
        params.use_authority_key_identifier_extension = true;
        params.is_ca = IsCa::NoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let certificate = request.signed_by(&self.issuer).map_err(|e| e.to_string())?;
        let id = renewal_id(certificate.der())?;
        Ok(Signed { chain_pem: format!("{}{}", certificate.pem(), self.pem), id })
    }
}

fn offset_time(at: Timestamp) -> Result<time::OffsetDateTime, String> {
    time::OffsetDateTime::from_unix_timestamp(at.as_second()).map_err(|e| e.to_string())
}

/// RFC 9773 section 4.1: the authority key identifier and the serial number, each base64url-encoded, joined by a dot.
fn renewal_id(der: &[u8]) -> Result<String, String> {
    let (_, certificate) = x509_parser::parse_x509_certificate(der).map_err(|e| e.to_string())?;
    let key_id = certificate
        .iter_extensions()
        .find_map(|extension| match extension.parsed_extension() {
            ParsedExtension::AuthorityKeyIdentifier(aki) => aki.key_identifier.as_ref().map(|id| id.0),
            _ => None,
        })
        .ok_or("the certificate has no authority key identifier")?;
    Ok(format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(key_id),
        URL_SAFE_NO_PAD.encode(certificate.tbs_certificate.raw_serial())
    ))
}
