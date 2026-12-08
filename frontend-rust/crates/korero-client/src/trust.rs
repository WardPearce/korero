//! Server certificate trust, following `docs/server-identity.md`.
//!
//! First contact uses [`probe`]: a TLS handshake that sends no credentials and reports the leaf
//! certificate's SPKI digest. The user compares it with the operator's and approves it. Every
//! later connection uses [`client_config`], which accepts only that key (or, for publicly trusted
//! servers, the platform trust store). The pinned verifier checks the digest, the certificate's
//! validity period, its key usage, the requested name against its SANs, and the handshake signature.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use x509_parser::prelude::*;

use crate::error::{Error, Result};
use crate::origin::Origin;

const PROBE_TIMEOUT: Duration = Duration::from_secs(8);

/// The crypto provider every connection uses.
pub fn provider() -> Arc<CryptoProvider> {
    static PROVIDER: OnceLock<Arc<CryptoProvider>> = OnceLock::new();
    // ring rather than aws-lc-rs keeps the native build free of extra C toolchain requirements.
    #[allow(deprecated)]
    PROVIDER.get_or_init(|| Arc::new(rustls::crypto::ring::default_provider())).clone()
}

/// A SHA-256 digest of a certificate's DER-encoded SubjectPublicKeyInfo.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint(pub [u8; 32]);

impl Fingerprint {
    pub fn of_certificate(der: &[u8]) -> Result<Self> {
        let (_, cert) = X509Certificate::from_der(der).map_err(|_| Error::Trust("The server sent a malformed certificate.".into()))?;
        Ok(Fingerprint(Sha256::digest(cert.tbs_certificate.subject_pki.raw).into()))
    }

    /// `sha256/` followed by padded standard base64, the format the server reports and displays.
    pub fn display(&self) -> String {
        use base64::Engine;
        format!("sha256/{}", base64::engine::general_purpose::STANDARD.encode(self.0))
    }

    pub fn parse(text: &str) -> Result<Self> {
        use base64::Engine;
        let invalid = || Error::Trust("Invalid certificate fingerprint.".into());
        let encoded = text.strip_prefix("sha256/").ok_or_else(invalid)?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).map_err(|_| invalid())?;
        Ok(Fingerprint(bytes.try_into().map_err(|_| invalid())?))
    }

    /// Hex in groups of four, easier to read aloud when comparing.
    pub fn grouped_hex(&self) -> String {
        let hex: String = self.0.iter().map(|b| format!("{b:02X}")).collect();
        hex.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join(" ")
    }
}

impl std::fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.display())
    }
}

impl serde::Serialize for Fingerprint {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.display())
    }
}

impl<'de> serde::Deserialize<'de> for Fingerprint {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Fingerprint::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// How a server's certificate is trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Trust {
    /// A certificate chain the platform trust store accepts, as for any HTTPS site.
    Public,
    /// The approved key of a self-signed or privately issued certificate.
    Pinned { fingerprint: Fingerprint },
}

/// What a credential-free TLS probe learned about a server.
#[derive(Clone, Debug)]
pub struct CertificateContact {
    pub origin: Origin,
    pub fingerprint: Fingerprint,
    /// The platform trust store accepts the chain for this host name.
    pub publicly_trusted: bool,
    pub subject: String,
    pub not_after: i64,
}

impl CertificateContact {
    /// The trust decision to use if the user approves without a manual comparison: the public
    /// chain when there is one, otherwise the presented key.
    pub fn suggested_trust(&self) -> Trust {
        if self.publicly_trusted {
            Trust::Public
        } else {
            Trust::Pinned { fingerprint: self.fingerprint }
        }
    }
}

fn server_name(origin: &Origin) -> Result<ServerName<'static>> {
    ServerName::try_from(origin.host()).map_err(|_| Error::InvalidAddress("The server address is not a valid host name.".into()))
}

fn platform_verifier() -> Result<Arc<dyn ServerCertVerifier>> {
    let verifier = rustls_platform_verifier::Verifier::new(provider())
        .map_err(|e| Error::Trust(format!("The system trust store is unavailable: {e}")))?;
    Ok(Arc::new(verifier))
}

/// Records what the server presented and lets the probe handshake finish. Nothing is sent over it.
#[derive(Debug)]
struct Recorder {
    seen: Mutex<Option<(CertificateDer<'static>, bool)>>,
    platform: Arc<dyn ServerCertVerifier>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for Recorder {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let trusted = self.platform.verify_server_cert(end_entity, intermediates, server_name, ocsp, now).is_ok();
        *self.seen.lock().unwrap() = Some((end_entity.clone().into_owned(), trusted));
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// Reads the certificate a server presents, without sending credentials.
pub async fn probe(origin: &Origin) -> Result<CertificateContact> {
    let recorder = Arc::new(Recorder { seen: Mutex::new(None), platform: platform_verifier()?, algorithms: provider().signature_verification_algorithms });
    let config = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::Trust(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(recorder.clone())
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let name = server_name(origin)?;
    let handshake = async {
        let tcp = TcpStream::connect((origin.host(), origin.port())).await.map_err(|e| Error::Network(e.to_string()))?;
        let mut stream = connector.connect(name, tcp).await.map_err(|e| Error::Network(e.to_string()))?;
        let _ = tokio::io::AsyncWriteExt::shutdown(&mut stream).await;
        Ok::<_, Error>(())
    };
    tokio::time::timeout(PROBE_TIMEOUT, handshake).await.map_err(|_| Error::Timeout)??;
    let (leaf, publicly_trusted) = recorder.seen.lock().unwrap().take().ok_or_else(|| Error::Trust("The server did not present a certificate.".into()))?;
    let (_, cert) = X509Certificate::from_der(&leaf).map_err(|_| Error::Trust("The server sent a malformed certificate.".into()))?;
    Ok(CertificateContact {
        origin: origin.clone(),
        fingerprint: Fingerprint::of_certificate(&leaf)?,
        publicly_trusted,
        subject: cert.subject().to_string(),
        not_after: cert.validity().not_after.timestamp(),
    })
}

/// Accepts exactly one approved public key, after checking the leaf the way a CA-issued
/// certificate would be checked, except for the issuer chain.
#[derive(Debug)]
struct PinnedVerifier {
    fingerprint: Fingerprint,
    algorithms: WebPkiSupportedAlgorithms,
}

fn bad_cert(error: rustls::CertificateError) -> rustls::Error {
    rustls::Error::InvalidCertificate(error)
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        _ocsp: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let (_, cert) = X509Certificate::from_der(end_entity).map_err(|_| bad_cert(rustls::CertificateError::BadEncoding))?;
        let digest: [u8; 32] = Sha256::digest(cert.tbs_certificate.subject_pki.raw).into();
        if digest != self.fingerprint.0 {
            return Err(bad_cert(rustls::CertificateError::ApplicationVerificationFailure));
        }
        let now = now.as_secs() as i64;
        let validity = cert.validity();
        if now < validity.not_before.timestamp() {
            return Err(bad_cert(rustls::CertificateError::NotValidYet));
        }
        if now >= validity.not_after.timestamp() {
            return Err(bad_cert(rustls::CertificateError::Expired));
        }
        if let Ok(Some(usage)) = cert.extended_key_usage() {
            if !usage.value.any && !usage.value.server_auth {
                return Err(bad_cert(rustls::CertificateError::InvalidPurpose));
            }
        }
        if let Ok(Some(usage)) = cert.key_usage() {
            if !usage.value.digital_signature() && !usage.value.key_encipherment() && !usage.value.key_agreement() {
                return Err(bad_cert(rustls::CertificateError::InvalidPurpose));
            }
        }
        // Name matching is independent of the chain, so webpki's checker applies as-is.
        let parsed = webpki::EndEntityCert::try_from(end_entity).map_err(|_| bad_cert(rustls::CertificateError::BadEncoding))?;
        parsed
            .verify_is_valid_for_subject_name(server_name)
            .map_err(|_| bad_cert(rustls::CertificateError::NotValidForName))?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// The TLS configuration for every HTTP and WebSocket connection to one server.
pub fn client_config(trust: Trust) -> Result<Arc<ClientConfig>> {
    let verifier: Arc<dyn ServerCertVerifier> = match trust {
        Trust::Public => platform_verifier()?,
        Trust::Pinned { fingerprint } => Arc::new(PinnedVerifier { fingerprint, algorithms: provider().signature_verification_algorithms }),
    };
    let mut config = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|e| Error::Trust(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_round_trips() {
        let fingerprint = Fingerprint([7u8; 32]);
        let text = fingerprint.display();
        assert!(text.starts_with("sha256/") && text.ends_with('='));
        assert_eq!(Fingerprint::parse(&text).unwrap(), fingerprint);
        assert!(Fingerprint::parse("sha256/AAAA").is_err());
        assert_eq!(fingerprint.grouped_hex().split(' ').count(), 16);
    }
}
