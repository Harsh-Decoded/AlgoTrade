//! TLS for connections that leave this computer (standard 10.8; brief ALG-5 rule K6). The server's certificate is
//! always checked against the computer's own certificate store (Windows certificate store, Linux system
//! certificates), through rustls with the ring crypto provider. There is no switch to turn the check off.

use std::sync::Arc;

use rustls::ClientConfig;
use rustls_platform_verifier::BuilderVerifierExt;

/// The client TLS settings shared by the REST calls and the price stream.
pub fn client_config() -> Result<Arc<ClientConfig>, rustls::Error> {
    // rustls 0.23.48 marks its ring provider deprecated because ring has no post-quantum key exchange. The provider
    // that has it (aws-lc-rs) brings in code under the OpenSSL licence, which is not on our licence list (standard
    // 7.1), so ring stays for now: known issue K-17.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_platform_verifier()?
        .with_no_client_auth();
    Ok(Arc::new(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_with_certificate_checks_and_no_client_certificate() {
        let config = client_config().unwrap();
        assert!(!config.client_auth_cert_resolver.has_certs());
    }
}
