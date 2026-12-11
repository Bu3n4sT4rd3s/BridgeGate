//! Cliente de señalización (WebSocket sobre TLS) con el certificado del servidor FIJADO: solo se
//! acepta el certificado cuyo SHA-256 coincide, así que nadie puede suplantar al servidor aunque
//! controle la red. Aun así, el servidor nunca ve secretos: lo importante va cifrado E2E con Noise.

use anyhow::{Context, Result, bail};
use puente_proto::{PeerMsg, ServerMsg};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::CryptoProvider,
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use sha2::{Digest, Sha256};
use std::{
    io::ErrorKind,
    net::{SocketAddr, TcpStream},
    sync::Arc,
    time::Duration,
};
use tungstenite::{Message, WebSocket};

/// Servidor propio del usuario (señalización + STUN/TURN).
pub const SIGNAL_ADDR: &str = "195.201.27.175:8443";
/// SHA-256 del certificado DER de `puente-signal` (servidor/certs/fingerprint.txt).
pub const SIGNAL_CERT_SHA256: &str = "be542d36c15398f0543e1fec44125d0ff39185f585ae3d8e8964c8cab2a30eea";

#[derive(Debug)]
struct Pinned {
    sha256: [u8; 32],
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let got: [u8; 32] = Sha256::digest(end_entity.as_ref()).into();
        if got == self.sha256 {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("certificado del servidor de señalización inesperado".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// Conexión TLS al servidor propio con el certificado fijado (señalización y actualizaciones).
pub fn tls_stream(addr: &str, cert_sha256: &str, timeout: Duration) -> Result<StreamOwned<ClientConnection, TcpStream>> {
    let sock_addr: SocketAddr = addr.parse().context("dirección del servidor")?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned { sha256: hex32(cert_sha256)?, provider }))
        .with_no_client_auth();
    let tcp = TcpStream::connect_timeout(&sock_addr, Duration::from_secs(5));
    // (Vita3K en Windows devuelve EAGAIN en vez de EINPROGRESS al conectar sin bloquear:
    // en la Vita, si pasa, se conecta de la forma normal)
    #[cfg(target_os = "vita")]
    let tcp = match tcp {
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => TcpStream::connect(sock_addr),
        r => r,
    };
    let tcp = tcp.context("no se puede contactar con el servidor")?;
    tcp.set_nodelay(true)?;
    tcp.set_read_timeout(Some(timeout))?;
    let name = ServerName::IpAddress(sock_addr.ip().into());
    let conn = ClientConnection::new(Arc::new(config), name)?;
    Ok(StreamOwned::new(conn, tcp))
}

type Ws = WebSocket<StreamOwned<ClientConnection, TcpStream>>;

pub struct SignalConn {
    ws: Ws,
    /// Nonce del challenge (lo firma el host para registrarse).
    pub nonce: Vec<u8>,
}

fn hex32(s: &str) -> Result<[u8; 32]> {
    let v = data_encoding::HEXLOWER_PERMISSIVE.decode(s.as_bytes()).context("huella hex inválida")?;
    v.try_into().map_err(|_| anyhow::anyhow!("la huella debe tener 32 bytes"))
}

impl SignalConn {
    pub fn connect(addr: &str, cert_sha256: &str) -> Result<Self> {
        let tls = tls_stream(addr, cert_sha256, Duration::from_secs(5))?;
        let url = format!("wss://{addr}/v1/ws");
        let (ws, _) = tungstenite::client(url.as_str(), tls).map_err(|e| anyhow::anyhow!("WebSocket: {e}"))?;
        let mut c = Self { ws, nonce: Vec::new() };
        match c.recv(Duration::from_secs(5))? {
            Some(ServerMsg::Challenge { nonce, version }) => {
                if version != puente_proto::SIGNAL_VERSION {
                    bail!("versión del servidor de señalización incompatible ({version})");
                }
                use base64::Engine;
                c.nonce = base64::engine::general_purpose::STANDARD.decode(nonce)?;
            }
            other => bail!("respuesta inesperada del servidor: {other:?}"),
        }
        Ok(c)
    }

    pub fn send(&mut self, m: &PeerMsg) -> Result<()> {
        let txt = serde_json::to_string(m)?;
        self.ws.send(Message::Text(txt.into())).map_err(|e| anyhow::anyhow!("envío de señalización: {e}"))
    }

    /// Espera un mensaje como mucho `timeout`. `Ok(None)` = no llegó nada a tiempo.
    pub fn recv(&mut self, timeout: Duration) -> Result<Option<ServerMsg>> {
        self.ws.get_mut().sock.set_read_timeout(Some(timeout.max(Duration::from_millis(1))))?;
        loop {
            match self.ws.read() {
                Ok(Message::Text(t)) => return Ok(Some(serde_json::from_str(&t)?)),
                Ok(Message::Close(_)) => bail!("el servidor de señalización cerró la conexión"),
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    return Ok(None);
                }
                Err(e) => bail!("señalización: {e}"),
            }
        }
    }
}
