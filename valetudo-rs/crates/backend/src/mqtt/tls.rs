//! The TLS setup for the broker connection: which authorities to trust,
//! whether to verify at all, and the client certificate.

use super::client::TlsOptions;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use std::sync::Arc;

/// Accepts whatever certificate the broker presents. The handshake
/// signatures are still checked, so the broker must hold the key to it.
#[derive(Debug)]
struct AcceptAnyCertificate(Arc<CryptoProvider>);

impl ServerCertVerifier for AcceptAnyCertificate {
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
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn certificates(pem: &str, what: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    let certificates = CertificateDer::pem_slice_iter(pem.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Invalid {what}: {e}"))?;
    if certificates.is_empty() {
        return Err(format!("Invalid {what}: no certificate found"));
    }
    Ok(certificates)
}

/// The authorities to trust: the configured one, or Mozilla's list.
fn roots(ca: &str) -> Result<RootCertStore, String> {
    let mut roots = RootCertStore::empty();
    if ca.trim().is_empty() {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    } else {
        for certificate in certificates(ca, "CA certificate")? {
            roots
                .add(certificate)
                .map_err(|e| format!("Invalid CA certificate: {e}"))?;
        }
    }
    Ok(roots)
}

pub fn client_config(options: &TlsOptions) -> Result<Arc<ClientConfig>, String> {
    #[expect(
        deprecated,
        reason = "ring is chosen for its size; that it has no post-quantum key exchange is accepted"
    )]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?;
    let builder = if options.ignore_certificate_errors {
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyCertificate(provider)))
    } else {
        builder.with_root_certificates(roots(&options.ca)?)
    };
    let config = match &options.client_certificate {
        Some((certificate, key)) => {
            let key = PrivateKeyDer::from_pem_slice(key.as_bytes())
                .map_err(|e| format!("Invalid client key: {e}"))?;
            builder
                .with_client_auth_cert(certificates(certificate, "client certificate")?, key)
                .map_err(|e| format!("Invalid client certificate: {e}"))?
        }
        None => builder.with_no_client_auth(),
    };
    Ok(Arc::new(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_trust_is_the_mozilla_list() {
        assert!(!roots("").unwrap().is_empty());
        assert!(client_config(&TlsOptions::default()).is_ok());
    }

    #[test]
    fn bad_pem_is_an_error() {
        assert!(roots("not a certificate").is_err());
        let options = TlsOptions {
            client_certificate: Some(("nope".into(), "nope".into())),
            ..TlsOptions::default()
        };
        assert!(client_config(&options).is_err());
    }

    #[test]
    fn certificate_errors_can_be_ignored() {
        let options = TlsOptions {
            ca: "ignored when nothing is verified".into(),
            ignore_certificate_errors: true,
            client_certificate: None,
        };
        assert!(client_config(&options).is_ok());
    }
}
