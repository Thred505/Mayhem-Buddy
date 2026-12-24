//! HTTPS to Riot's two local APIs on 127.0.0.1: the League Client API (Basic auth with the
//! lockfile's password) and the game's Live Client Data API (port 2999, no auth).
//!
//! Both serve certificates made by Riot's own root, `certs/riotgames.pem` (published at
//! developer.riotgames.com/docs/lol). That root is a v1 certificate signed with SHA-1, which webpki
//! refuses, and the server certificates don't name 127.0.0.1. So Augur checks what matters on
//! this machine: the server's certificate is signed by Riot's root key, and the handshake is signed
//! by that certificate's key. Checking is never turned off.

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const LIVE_PORT: u16 = 2999;
/// A request's deadline for the small reads the game loop makes all the time, which mustn't hold it
/// up. At most 250 ms of it goes to connecting.
pub const QUICK: Duration = Duration::from_millis(750);
/// A request's deadline for the rare big reads, like a game's match history, and for `--check`. At
/// most 1 s of it goes to connecting.
pub const SLOW: Duration = Duration::from_secs(3);

/// The share of a request's deadline its connect may take: a third.
pub fn connect_share(deadline: Duration) -> Duration {
    deadline / 3
}

/// A refused connect's words: nothing listens on the port (League closed, or the game not up yet).
pub const REFUSED: &str = "connection refused";
/// The start of a failed TLS handshake's words, before rustls's reason.
pub const TLS: &str = "TLS: ";
/// The start of a request that ran out its deadline's words, and of a connect that ran out its share's.
pub const TIMED_OUT: &str = "timed out after";
pub const NO_CONNECT: &str = "couldn't connect within";

/// The error of a request that ran out its deadline.
pub fn timed_out_after(deadline: Duration) -> String {
    format!("{TIMED_OUT} {} ms", deadline.as_millis())
}

/// The error of a connect that ran out its share of the deadline.
pub fn no_connect_within(within: Duration) -> String {
    format!("{NO_CONNECT} {} ms", within.as_millis())
}

/// A failed connect in Augur's words when it ran out its share or was refused, so a count of them
/// doesn't hang on the system's wording; any other failure as the system says it.
fn connect_failed(e: &io::Error, within: Duration) -> String {
    match e.kind() {
        io::ErrorKind::TimedOut => no_connect_within(within),
        io::ErrorKind::ConnectionRefused => REFUSED.to_string(),
        _ => e.to_string(),
    }
}

/// A failed write in Augur's words when TLS failed (the handshake runs at the first write): `TLS` and
/// rustls's reason; any other as the system says it.
fn io_failed(e: &io::Error) -> String {
    match e.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>()) {
        Some(tls) => format!("{TLS}{tls}"),
        None => e.to_string(),
    }
}

const RIOT_ROOT: &[u8] = include_bytes!("../certs/riotgames.pem");
/// Bodies above this are refused. A late-game `allgamedata` is a few hundred KB.
const MAX_BODY: usize = 16 * 1024 * 1024;
const MAX_HEAD: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Response {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub struct LocalApi {
    config: Arc<rustls::ClientConfig>,
}

impl LocalApi {
    /// Checks servers against Riot's root.
    pub fn new() -> LocalApi {
        LocalApi::with_root(RIOT_ROOT).expect("Riot's root certificate is built in and valid")
    }

    /// Checks servers against the RSA root in `pem`. `None` when it isn't one.
    pub fn with_root(pem: &[u8]) -> Option<LocalApi> {
        let verifier = Arc::new(RootKeyVerifier::from_pem(pem)?);
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .ok()?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_no_client_auth();
        Some(LocalApi { config: Arc::new(config) })
    }

    /// GET `path` on 127.0.0.1:`port`, given up once `deadline` has passed: connecting may take a
    /// third of it, and the TLS handshake, the request and every read share the rest. With
    /// `password`, sends Basic auth as user `riot`. Errors name the port and path, never the password.
    pub fn get(
        &self,
        port: u16,
        path: &str,
        password: Option<&str>,
        deadline: Duration,
    ) -> Result<Response, String> {
        self.request("GET", port, path, password, None, deadline)
    }

    /// PATCH `path` on 127.0.0.1:`port` with the JSON body `json`, as `get` does its GET.
    pub fn patch(
        &self,
        port: u16,
        path: &str,
        password: Option<&str>,
        json: &str,
        deadline: Duration,
    ) -> Result<Response, String> {
        self.request("PATCH", port, path, password, Some(json), deadline)
    }

    /// `method` on 127.0.0.1:`port`, checked against Riot's root, with a JSON `body` when there is one.
    fn request(
        &self,
        method: &str,
        port: u16,
        path: &str,
        password: Option<&str>,
        body: Option<&str>,
        deadline: Duration,
    ) -> Result<Response, String> {
        let end = Instant::now() + deadline;
        let at = format!("127.0.0.1:{port}{path}");
        let fail = |e: String| format!("{at}: {e}");
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let within = connect_share(deadline);
        let tcp = TcpStream::connect_timeout(&addr, within).map_err(|e| fail(connect_failed(&e, within)))?;
        let name = ServerName::IpAddress(Ipv4Addr::LOCALHOST.into());
        let conn =
            rustls::ClientConnection::new(self.config.clone(), name).map_err(|e| fail(e.to_string()))?;
        let mut tls = rustls::StreamOwned::new(conn, Timed { tcp, end, deadline });
        let auth = password
            .map(|p| format!("Authorization: Basic {}\r\n", base64(format!("riot:{p}").as_bytes())))
            .unwrap_or_default();
        let content = body
            .map(|b| format!("Content-Type: application/json\r\nContent-Length: {}\r\n", b.len()))
            .unwrap_or_default();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\n{content}{auth}Connection: close\r\n\r\n{}",
            body.unwrap_or_default()
        );
        tls.write_all(request.as_bytes()).map_err(|e| fail(io_failed(&e)))?;
        read_response(&mut tls).map_err(fail)
    }
}

impl Default for LocalApi {
    fn default() -> Self {
        LocalApi::new()
    }
}

/// The socket under the TLS. Each read and write waits only for the time left until `end`, so the
/// whole request ends by then however the server's bytes come.
struct Timed {
    tcp: TcpStream,
    end: Instant,
    deadline: Duration,
}

impl Timed {
    /// The time left until `end`, or the timeout error once there is none.
    fn left(&self) -> io::Result<Duration> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() { Err(self.timed_out()) } else { Ok(left) }
    }

    fn timed_out(&self) -> io::Error {
        io::Error::new(io::ErrorKind::TimedOut, timed_out_after(self.deadline))
    }

    /// The socket's timeout was the time left, so its firing means the deadline passed.
    fn or_timed_out<T>(&self, r: io::Result<T>) -> io::Result<T> {
        r.map_err(|e| match e.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => self.timed_out(),
            _ => e,
        })
    }
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.tcp.set_read_timeout(Some(self.left()?))?;
        let r = self.tcp.read(buf);
        self.or_timed_out(r)
    }
}

impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tcp.set_write_timeout(Some(self.left()?))?;
        let r = self.tcp.write(buf);
        self.or_timed_out(r)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Some bytes, or 0 at the end. A TLS close without close_notify counts as the end.
fn read_some(r: &mut impl Read, buf: &mut [u8]) -> Result<usize, String> {
    match r.read(buf) {
        Ok(n) => Ok(n),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(0),
        Err(e) => Err(e.to_string()),
    }
}

/// One HTTP/1.1 response: the status and the body, by Content-Length, chunks, or to the end.
fn read_response(r: &mut impl Read) -> Result<Response, String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    let head_end = loop {
        if let Some(i) = find(&buf, b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > MAX_HEAD {
            return Err("response head too long".into());
        }
        let n = read_some(r, &mut chunk)?;
        if n == 0 {
            return Err("connection closed before a response".into());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = std::str::from_utf8(&buf[..head_end]).map_err(|_| "response head isn't text")?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or("no status line")?;
    // These end at their head (RFC 9112 6.3): a client keeping the connection open sends no more.
    // (An interim 1xx isn't one to stop at; nothing here asks for one.)
    if status == 204 || status == 304 {
        return Ok(Response { status, body: Vec::new() });
    }
    let (mut length, mut chunked) = (None, false);
    for (key, value) in lines.filter_map(|l| l.split_once(':')) {
        let (key, value) = (key.trim(), value.trim());
        if key.eq_ignore_ascii_case("content-length") {
            length = value.parse::<usize>().ok();
        } else if key.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value.to_ascii_lowercase().contains("chunked");
        }
    }
    let mut body = buf.split_off(head_end);
    let mut chunk_end = ChunkEnd::default();
    loop {
        let complete =
            if chunked { chunk_end.reached(&body)? } else { length.is_some_and(|n| body.len() >= n) };
        if complete {
            break;
        }
        if body.len() > MAX_BODY {
            return Err("response too large".into());
        }
        let n = read_some(r, &mut chunk)?;
        if n == 0 {
            if chunked || length.is_some() {
                return Err("connection closed in the middle of a response".into());
            }
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    if chunked {
        body = dechunk(&body)?.unwrap_or_default();
    } else if let Some(n) = length {
        body.truncate(n);
    }
    Ok(Response { status, body })
}

/// Finds where a chunked body ends as its bytes come in. Chunk data is stepped over, not searched,
/// and each call searches a size line only from where the last one stopped, so the work stays
/// linear in the body however its bytes are split.
#[derive(Default)]
struct ChunkEnd {
    /// Where the next chunk-size line starts. Past the bytes so far while a chunk is still coming.
    line: usize,
    /// How much of that line has been searched for its end.
    searched: usize,
    /// The bytes searched in all, for the test that this stays linear.
    #[cfg(test)]
    looked: usize,
}

impl ChunkEnd {
    /// Whether `body`, all of it so far, has come to the last chunk, the one of size 0.
    fn reached(&mut self, body: &[u8]) -> Result<bool, String> {
        while body.len() > self.line {
            let from = self.line + self.searched;
            let found = find(&body[from..], b"\r\n");
            #[cfg(test)]
            {
                self.looked += found.map_or(body.len() - from, |i| i + 2);
            }
            let Some(i) = found else {
                // The last byte may be a CR whose LF is still to come.
                self.searched = body.len() - 1 - self.line;
                return Ok(false);
            };
            let size = chunk_size(&body[self.line..from + i])?;
            if size == 0 {
                return Ok(true);
            }
            // Past this chunk's data and the CRLF that ends it.
            self.line = from + i + 2 + size + 2;
            self.searched = 0;
        }
        Ok(false)
    }
}

/// A chunk's size from its line, which may carry extensions after a `;`.
fn chunk_size(line: &[u8]) -> Result<usize, String> {
    std::str::from_utf8(line)
        .ok()
        .and_then(|s| usize::from_str_radix(s.split(';').next().unwrap_or("").trim(), 16).ok())
        .filter(|&n| n <= MAX_BODY)
        .ok_or_else(|| "bad chunk size".to_string())
}

/// The body of a whole chunked message, or `None` while more is needed.
fn dechunk(mut data: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let mut out = Vec::new();
    loop {
        let Some(i) = find(data, b"\r\n") else { return Ok(None) };
        let size = chunk_size(&data[..i])?;
        data = &data[i + 2..];
        if size == 0 {
            return Ok(Some(out));
        }
        if data.len() < size + 2 {
            return Ok(None);
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
}

// --- The certificate check --------------------------------------------------------------------

/// One DER element: its tag, its contents, the whole element, and what follows it.
type Element<'a> = (u8, &'a [u8], &'a [u8], &'a [u8]);

fn tlv(input: &[u8]) -> Option<Element<'_>> {
    let (&tag, rest) = input.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (len, rest) = if first < 0x80 {
        (first as usize, rest)
    } else {
        let n = (first & 0x7f) as usize;
        if n == 0 || n > 4 || rest.len() < n {
            return None;
        }
        (rest[..n].iter().fold(0usize, |a, &b| a << 8 | b as usize), &rest[n..])
    };
    if rest.len() < len {
        return None;
    }
    let header = input.len() - rest.len();
    Some((tag, &rest[..len], &input[..header + len], &rest[len..]))
}

const SEQUENCE: u8 = 0x30;
const BIT_STRING: u8 = 0x03;
const OID: u8 = 0x06;
const VERSION: u8 = 0xa0;

/// The parts of an X.509 certificate the check needs. A v1 certificate has no version field.
struct Cert<'a> {
    /// The signed part, whole.
    tbs: &'a [u8],
    sig_oid: &'a [u8],
    signature: &'a [u8],
    issuer: &'a [u8],
    subject: &'a [u8],
    key_oid: &'a [u8],
    key: &'a [u8],
}

fn bits(content: &[u8]) -> Option<&[u8]> {
    match content.split_first() {
        Some((0, b)) => Some(b),
        _ => None,
    }
}

fn oid_in(algorithm: &[u8]) -> Option<&[u8]> {
    let (tag, oid, _, _) = tlv(algorithm)?;
    (tag == OID).then_some(oid)
}

fn parse_cert(der: &[u8]) -> Option<Cert<'_>> {
    let (SEQUENCE, cert, _, _) = tlv(der)? else { return None };
    let (SEQUENCE, fields, tbs, rest) = tlv(cert)? else { return None };
    let (SEQUENCE, sig_alg, _, rest) = tlv(rest)? else { return None };
    let (BIT_STRING, sig, _, _) = tlv(rest)? else { return None };
    let mut r = fields;
    let (tag, _, _, after_version) = tlv(r)?;
    if tag == VERSION {
        r = after_version;
    }
    let (_, _, _, r) = tlv(r)?; // serial number
    let (_, _, _, r) = tlv(r)?; // signature algorithm, again
    let (SEQUENCE, _, issuer, r) = tlv(r)? else { return None };
    let (_, _, _, r) = tlv(r)?; // validity
    let (SEQUENCE, _, subject, r) = tlv(r)? else { return None };
    let (SEQUENCE, spki, _, _) = tlv(r)? else { return None };
    let (SEQUENCE, key_alg, _, rest) = tlv(spki)? else { return None };
    let (BIT_STRING, key, _, _) = tlv(rest)? else { return None };
    Some(Cert {
        tbs,
        sig_oid: oid_in(sig_alg)?,
        signature: bits(sig)?,
        issuer,
        subject,
        key_oid: oid_in(key_alg)?,
        key: bits(key)?,
    })
}

// Object identifiers (their DER contents).
const SHA1_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x05];
const SHA256_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0b];
const SHA384_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0c];
const SHA512_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0d];
const RSA_KEY: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
const EC_KEY: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];

/// The certificate's signature algorithm. SHA-1 is in the list because Riot's certificates use it.
fn cert_signature(oid: &[u8]) -> Option<&'static dyn ring::signature::VerificationAlgorithm> {
    use ring::signature::*;
    Some(match oid {
        SHA1_RSA => &RSA_PKCS1_2048_8192_SHA1_FOR_LEGACY_USE_ONLY,
        SHA256_RSA => &RSA_PKCS1_2048_8192_SHA256,
        SHA384_RSA => &RSA_PKCS1_2048_8192_SHA384,
        SHA512_RSA => &RSA_PKCS1_2048_8192_SHA512,
        _ => return None,
    })
}

/// Takes a server certificate when the root's key signed it. Names and dates aren't checked: the
/// servers are on 127.0.0.1 and their certificates don't name it.
#[derive(Debug)]
struct RootKeyVerifier {
    root_subject: Vec<u8>,
    root_key: Vec<u8>,
}

impl RootKeyVerifier {
    fn from_pem(pem: &[u8]) -> Option<RootKeyVerifier> {
        let der = CertificateDer::from_pem_slice(pem).ok()?;
        let root = parse_cert(&der)?;
        (root.key_oid == RSA_KEY)
            .then(|| RootKeyVerifier { root_subject: root.subject.to_vec(), root_key: root.key.to_vec() })
    }

    fn check(&self, der: &[u8]) -> Result<(), String> {
        let cert = parse_cert(der).ok_or("the server's certificate doesn't parse")?;
        if cert.issuer != self.root_subject.as_slice() {
            return Err("the server's certificate isn't from Riot's root".into());
        }
        let algorithm =
            cert_signature(cert.sig_oid).ok_or("the server's certificate uses an unknown signature")?;
        ring::signature::UnparsedPublicKey::new(algorithm, &self.root_key)
            .verify(cert.tbs, cert.signature)
            .map_err(|_| "the server's certificate isn't signed by Riot's root".to_string())
    }

    fn check_signed(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        use ring::signature::*;
        let bad = || rustls::Error::General("the server's handshake signature is wrong".into());
        let c = parse_cert(cert).ok_or_else(bad)?;
        let algorithm: &'static dyn VerificationAlgorithm = match (dss.scheme, c.key_oid) {
            (SignatureScheme::RSA_PKCS1_SHA256, RSA_KEY) => &RSA_PKCS1_2048_8192_SHA256,
            (SignatureScheme::RSA_PKCS1_SHA384, RSA_KEY) => &RSA_PKCS1_2048_8192_SHA384,
            (SignatureScheme::RSA_PKCS1_SHA512, RSA_KEY) => &RSA_PKCS1_2048_8192_SHA512,
            (SignatureScheme::RSA_PSS_SHA256, RSA_KEY) => &RSA_PSS_2048_8192_SHA256,
            (SignatureScheme::RSA_PSS_SHA384, RSA_KEY) => &RSA_PSS_2048_8192_SHA384,
            (SignatureScheme::RSA_PSS_SHA512, RSA_KEY) => &RSA_PSS_2048_8192_SHA512,
            (SignatureScheme::ECDSA_NISTP256_SHA256, EC_KEY) => &ECDSA_P256_SHA256_ASN1,
            (SignatureScheme::ECDSA_NISTP384_SHA384, EC_KEY) => &ECDSA_P384_SHA384_ASN1,
            _ => return Err(bad()),
        };
        UnparsedPublicKey::new(algorithm, c.key).verify(message, dss.signature()).map_err(|_| bad())?;
        Ok(HandshakeSignatureValid::assertion())
    }
}

impl ServerCertVerifier for RootKeyVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.check(end_entity).map_err(rustls::Error::General)?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.check_signed(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.check_signed(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        use SignatureScheme::*;
        vec![
            RSA_PSS_SHA256,
            RSA_PSS_SHA384,
            RSA_PSS_SHA512,
            RSA_PKCS1_SHA256,
            RSA_PKCS1_SHA384,
            RSA_PKCS1_SHA512,
            ECDSA_NISTP256_SHA256,
            ECDSA_NISTP384_SHA384,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::PrivateKeyDer;
    use std::sync::mpsc;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tls");

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{FIXTURES}/{name}")).unwrap()
    }

    fn der(name: &str) -> CertificateDer<'static> {
        CertificateDer::from_pem_slice(&fixture(name)).unwrap()
    }

    #[test]
    fn base64_pads_like_the_standard() {
        // A credential, a fixture's too, isn't printed when this fails: the test's output is public.
        assert!(base64(b"riot:pw") == "cmlvdDpwdw==", "the credential isn't encoded as the standard does");
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"abc"), "YWJj");
        assert_eq!(base64(b""), "");
    }

    #[test]
    fn the_two_deadline_errors_are_augur_s_own_words() {
        let ms = Duration::from_millis;
        assert_eq!(connect_share(ms(750)), ms(250));
        assert_eq!(timed_out_after(ms(750)), "timed out after 750 ms");
        assert_eq!(no_connect_within(ms(250)), "couldn't connect within 250 ms");
        // A connect that ran out its share says so in those words; any other failure is the system's.
        let ran_out = io::Error::from(io::ErrorKind::TimedOut);
        assert_eq!(connect_failed(&ran_out, ms(250)), "couldn't connect within 250 ms");
        let refused = io::Error::from(io::ErrorKind::ConnectionRefused);
        assert_eq!(connect_failed(&refused, ms(250)), REFUSED);
    }

    /// Hands out its bytes `step` at a time at most, as a socket can.
    struct Trickle {
        data: Vec<u8>,
        at: usize,
        step: usize,
    }

    impl Read for Trickle {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.step.min(buf.len()).min(self.data.len() - self.at);
            buf[..n].copy_from_slice(&self.data[self.at..self.at + n]);
            self.at += n;
            Ok(n)
        }
    }

    fn response(raw: &str) -> Result<Response, String> {
        read_response(&mut Trickle { data: raw.as_bytes().to_vec(), at: 0, step: 3 })
    }

    #[test]
    fn a_chunked_body_split_anywhere_reads_the_same() {
        let raw = concat!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            "4\r\nWi\r\n\r\n6;x=y\r\npedia!\r\n0\r\n\r\n"
        );
        for step in 1..=raw.len() {
            let r = read_response(&mut Trickle { data: raw.as_bytes().to_vec(), at: 0, step });
            assert_eq!(r.map(|r| r.text()), Ok("Wi\r\npedia!".to_string()), "{step} at a time");
        }
    }

    /// 4 MB in 1 KB chunks, chunked, and the data alone. The data has CRs and LFs in it.
    fn big_chunked() -> (Vec<u8>, Vec<u8>) {
        let data: Vec<u8> = (0..4 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
        let mut chunked = Vec::new();
        for c in data.chunks(1024) {
            chunked.extend_from_slice(format!("{:x}\r\n", c.len()).as_bytes());
            chunked.extend_from_slice(c);
            chunked.extend_from_slice(b"\r\n");
        }
        chunked.extend_from_slice(b"0\r\n\r\n");
        (chunked, data)
    }

    #[test]
    fn decodes_a_big_chunked_body_read_16_kb_at_a_time() {
        let (chunked, data) = big_chunked();
        let mut raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        raw.extend_from_slice(&chunked);
        let r = read_response(&mut Trickle { data: raw, at: 0, step: 16 * 1024 }).unwrap();
        assert_eq!((r.status, r.body.len()), (200, data.len()));
        assert!(r.body == data, "the body isn't the chunks' data");
    }

    #[test]
    fn finding_where_a_chunked_body_ends_takes_one_pass_at_most() {
        // Many small chunks, and one chunk whose size line runs 1 MB before its CRLF. Searching
        // that line from its start again on each 16 KB read would look at about 35 MB.
        let mut long_line = format!("4;{}\r\nWiki\r\n", "x".repeat(1024 * 1024)).into_bytes();
        long_line.extend_from_slice(b"0\r\n\r\n");
        for chunked in [big_chunked().0, long_line] {
            let mut end = ChunkEnd::default();
            let reads = chunked.len().div_ceil(16 * 1024);
            for n in (16 * 1024..chunked.len()).step_by(16 * 1024) {
                assert!(!end.reached(&chunked[..n]).unwrap(), "ended at {n} of {}", chunked.len());
            }
            assert!(end.reached(&chunked).unwrap());
            // Each read's last byte may be looked at again: a CR whose LF comes with the next.
            let most = chunked.len() + reads;
            assert!(end.looked <= most, "{} bytes looked at for {}", end.looked, chunked.len());
        }
    }

    #[test]
    fn reads_responses_by_length_by_chunks_and_to_the_end() {
        let r = response("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhelloEXTRA").unwrap();
        assert_eq!((r.status, r.text().as_str()), (200, "hello"));
        let r = response(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n6;x=y\r\npedia!\r\n0\r\n\r\n",
        )
        .unwrap();
        assert_eq!(r.text(), "Wikipedia!");
        let r =
            response("HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\n\r\n{\"x\":1}").unwrap();
        assert_eq!((r.status, r.text().as_str()), (404, "{\"x\":1}"));
        assert!(response("HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nshort").is_err());
        assert!(response("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWi").is_err());
        assert!(response("").is_err());
    }

    #[test]
    fn refuses_oversized_chunk_sizes_without_panicking() {
        assert!(
            response("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\nx").is_err()
        );
        let over = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\nx", MAX_BODY + 1);
        assert!(response(&over).is_err());
    }

    /// `raw` read 16 KB at a time.
    fn read_16k(raw: Vec<u8>) -> Result<Response, String> {
        read_response(&mut Trickle { data: raw, at: 0, step: 16 * 1024 })
    }

    #[test]
    fn a_head_over_its_cap_is_refused() {
        let mut raw = b"HTTP/1.1 200 OK\r\nX-Long: ".to_vec();
        raw.resize(raw.len() + MAX_HEAD + 1024, b'a');
        assert_eq!(read_16k(raw).unwrap_err(), "response head too long");
    }

    /// The body's length, or why it was refused: a refusal that stops working shows a number, not the
    /// body.
    fn length_16k(raw: Vec<u8>) -> Result<usize, String> {
        read_16k(raw).map(|r| r.body.len())
    }

    #[test]
    fn a_body_over_its_cap_is_refused_by_its_length_or_read_to_its_end() {
        let body = vec![b'x'; MAX_BODY + 32 * 1024];
        let by_length =
            [format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes(), body.clone()]
                .concat();
        assert_eq!(length_16k(by_length), Err("response too large".into()));
        let to_the_end = [b"HTTP/1.1 200 OK\r\n\r\n".to_vec(), body].concat();
        assert_eq!(length_16k(to_the_end), Err("response too large".into()));
    }

    #[test]
    fn a_chunked_body_over_its_cap_in_small_chunks_is_refused() {
        // Chunks of 1 MiB, each under the cap, 17 in all, and no last chunk.
        let chunk = [b"100000\r\n".to_vec(), vec![b'x'; 1 << 20], b"\r\n".to_vec()].concat();
        let mut raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        for _ in 0..17 {
            raw.extend_from_slice(&chunk);
        }
        assert_eq!(length_16k(raw), Err("response too large".into()));
    }

    #[test]
    fn takes_certificates_signed_by_the_root_key_only() {
        let v = RootKeyVerifier::from_pem(&fixture("root.pem")).unwrap();
        assert_eq!(v.check(&der("leaf-v1-sha1.pem")), Ok(()), "v1 and SHA-1, like Riot's");
        assert_eq!(v.check(&der("leaf-v3-sha256.pem")), Ok(()));
        // Same issuer name as the root, different key.
        let err = v.check(&der("leaf-impostor.pem")).unwrap_err();
        assert!(err.contains("isn't signed by Riot's root"), "{err}");
        assert!(v.check(b"not a certificate").is_err());
    }

    #[test]
    fn riots_root_is_built_in() {
        let riot = RootKeyVerifier::from_pem(RIOT_ROOT).unwrap();
        let err = riot.check(&der("leaf-v3-sha256.pem")).unwrap_err();
        assert!(err.contains("isn't from Riot's root"), "{err}");
        let _ = LocalApi::new();
    }

    /// Always serves the one certificate. rustls's `with_single_cert` refuses a v1 certificate.
    #[derive(Debug)]
    struct One(Arc<rustls::sign::CertifiedKey>);

    impl rustls::server::ResolvesServerCert for One {
        fn resolve(&self, _: rustls::server::ClientHello<'_>) -> Option<Arc<rustls::sign::CertifiedKey>> {
            Some(self.0.clone())
        }
    }

    /// A one-request HTTPS server on 127.0.0.1 with the leaf certificate `cert`. It answers `reply`
    /// and sends the request it got back on the channel.
    fn serve(cert: &str, tls13: bool, reply: &'static str) -> (u16, mpsc::Receiver<String>) {
        serve_paced(cert, tls13, reply, None, None)
    }

    /// `serve`, holding the connection open for `hold` after the reply, as a keep-alive server
    /// would.
    fn serve_held(reply: &'static str, hold: Duration) -> (u16, mpsc::Receiver<String>) {
        serve_paced("leaf-v3-sha256.pem", true, reply, None, Some(hold))
    }

    /// `serve`, sending the reply a byte at a time with `pace` between bytes when there is one.
    fn serve_paced(
        cert: &str,
        tls13: bool,
        reply: &'static str,
        pace: Option<Duration>,
        hold: Option<Duration>,
    ) -> (u16, mpsc::Receiver<String>) {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let key = provider
            .key_provider
            .load_private_key(PrivateKeyDer::from_pem_slice(&fixture("leaf.key")).unwrap());
        let certified = rustls::sign::CertifiedKey::new(vec![der(cert)], key.unwrap());
        let versions: &[&rustls::SupportedProtocolVersion] =
            if tls13 { &[&rustls::version::TLS13] } else { &[&rustls::version::TLS12] };
        let config = Arc::new(
            rustls::ServerConfig::builder_with_provider(provider)
                .with_protocol_versions(versions)
                .unwrap()
                .with_no_client_auth()
                .with_cert_resolver(Arc::new(One(Arc::new(certified)))),
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            let mut tls = rustls::StreamOwned::new(rustls::ServerConnection::new(config).unwrap(), socket);
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            while find(&request, b"\r\n\r\n").is_none() || request.len() < head_and_body(&request) {
                match tls.read(&mut buf) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => request.extend_from_slice(&buf[..n]),
                }
            }
            let _ = tx.send(String::from_utf8_lossy(&request).into_owned());
            match pace {
                None => {
                    let _ = tls.write_all(reply.as_bytes());
                }
                Some(pace) => {
                    let _ = tls.sock.set_nodelay(true);
                    for byte in reply.as_bytes() {
                        if tls.write_all(&[*byte]).and_then(|()| tls.flush()).is_err() {
                            return;
                        }
                        std::thread::sleep(pace);
                    }
                }
            }
            let _ = tls.flush();
            if let Some(hold) = hold {
                std::thread::sleep(hold);
            }
            tls.conn.send_close_notify();
            let _ = tls.flush();
        });
        (port, rx)
    }

    /// An HTTPS server on 127.0.0.1 for `count` requests, one a connection, as the League client
    /// and the game answer: each gets a 64 KiB JSON body with its Content-Length, then the
    /// connection is closed with `close_notify`.
    fn serve_many(tls13: bool, count: usize) -> u16 {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let key = provider
            .key_provider
            .load_private_key(PrivateKeyDer::from_pem_slice(&fixture("leaf.key")).unwrap());
        let certified = rustls::sign::CertifiedKey::new(vec![der("leaf-v3-sha256.pem")], key.unwrap());
        let versions: &[&rustls::SupportedProtocolVersion] =
            if tls13 { &[&rustls::version::TLS13] } else { &[&rustls::version::TLS12] };
        let config = Arc::new(
            rustls::ServerConfig::builder_with_provider(provider)
                .with_protocol_versions(versions)
                .unwrap()
                .with_no_client_auth()
                .with_cert_resolver(Arc::new(One(Arc::new(certified)))),
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let body = format!("{{\"data\":\"{}\"}}", "x".repeat((64 << 10) - 11));
            let reply = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            for _ in 0..count {
                let Ok((socket, _)) = listener.accept() else { return };
                // The reply and its close in one go, not held back for the client's ack.
                let _ = socket.set_nodelay(true);
                let server = rustls::ServerConnection::new(config.clone()).unwrap();
                let mut tls = rustls::StreamOwned::new(server, socket);
                let (mut request, mut buf) = (Vec::new(), [0u8; 1024]);
                while find(&request, b"\r\n\r\n").is_none() {
                    match tls.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                let _ = tls.write_all(reply.as_bytes());
                tls.conn.send_close_notify();
                let _ = tls.flush();
            }
        });
        port
    }

    /// The client's own heap over many requests, half on TLS 1.3 and half on TLS 1.2: what it
    /// keeps between them (its resumption cache) fills in the first few and stays. Measured +0 B
    /// from request 20 to 100, in about 5 s in a debug build: on Linux each request waits ~45 ms for
    /// the server's delayed ack (the client's socket keeps Nagle on), which a Windows PC doesn't
    /// (about 7 ms a request in its logs). A leak of 256 bytes a request fails it at 20 KB.
    #[test]
    fn a_hundred_requests_hold_nothing_more() {
        let api = LocalApi::with_root(&fixture("root.pem")).unwrap();
        let ports = [serve_many(true, 50), serve_many(false, 50)];
        let mut after_20 = 0;
        for i in 0..100 {
            let r = api.get(ports[i % 2], "/liveclientdata/allgamedata", Some("pw"), SLOW).unwrap();
            assert_eq!((r.status, r.body.len()), (200, 64 << 10), "request {i}");
            drop(r);
            if i == 19 {
                after_20 = crate::heap::live();
            }
        }
        let grew = crate::heap::live() - after_20;
        assert!(grew <= 8 << 10, "{grew} more bytes held after 100 requests than after 20");
    }

    /// The length of a request's head plus the body its Content-Length names; the head alone
    /// until the head is all there.
    fn head_and_body(request: &[u8]) -> usize {
        let Some(end) = find(request, b"\r\n\r\n") else { return usize::MAX };
        let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
        let body = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length: "))
            .and_then(|n| n.trim().parse::<usize>().ok())
            .unwrap_or(0);
        end + 4 + body
    }

    /// `request` with its Authorization header's value as "…": a failing test prints this, and its
    /// output is public, so no credential is in it, a fixture's either.
    fn hide_auth(request: &str) -> String {
        const KEY: &str = "Authorization: ";
        let Some(at) = request.find(KEY) else { return request.to_string() };
        let from = at + KEY.len();
        let end = request[from..].find("\r\n").map_or(request.len(), |e| from + e);
        format!("{}…{}", &request[..from], &request[end..])
    }

    /// `request` is `expected`, said without either one's Authorization value when it isn't.
    fn assert_request(request: &str, expected: &str) {
        assert_eq!(hide_auth(request), hide_auth(expected));
        assert!(request == expected, "the request's Authorization header isn't the one expected");
    }

    #[test]
    fn a_hidden_request_keeps_all_but_its_credential() {
        // Not a credential, so this test's own failure prints none.
        let request = "GET /x HTTP/1.1\r\nAuthorization: some value\r\nConnection: close\r\n\r\n";
        assert_eq!(hide_auth(request), "GET /x HTTP/1.1\r\nAuthorization: …\r\nConnection: close\r\n\r\n");
        assert_eq!(hide_auth("GET /x HTTP/1.1\r\n\r\n"), "GET /x HTTP/1.1\r\n\r\n");
    }

    #[test]
    fn get_sends_the_same_request_as_before() {
        let api = LocalApi::with_root(&fixture("root.pem")).unwrap();
        let (port, request) =
            serve("leaf-v3-sha256.pem", true, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        api.get(port, "/lol-gameflow/v1/session", Some("pw"), SLOW).unwrap();
        assert_request(
            &request.recv().unwrap(),
            &format!(
                "GET /lol-gameflow/v1/session HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\n\
                 Authorization: Basic cmlvdDpwdw==\r\nConnection: close\r\n\r\n"
            ),
        );
    }

    #[test]
    fn patch_sends_json_with_its_length_and_basic_auth() {
        let api = LocalApi::with_root(&fixture("root.pem")).unwrap();
        let (port, request) = serve("leaf-v3-sha256.pem", true, "HTTP/1.1 204 No Content\r\n\r\n");
        let body = r#"{"spell1Id":4,"spell2Id":32}"#;
        let r = api.patch(port, "/lol-champ-select/v1/session/my-selection", Some("pw"), body, SLOW).unwrap();
        assert_eq!((r.status, r.text().as_str()), (204, ""));
        assert_request(
            &request.recv().unwrap(),
            &format!(
                "PATCH /lol-champ-select/v1/session/my-selection HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
                 Accept: application/json\r\nContent-Type: application/json\r\nContent-Length: 28\r\n\
                 Authorization: Basic cmlvdDpwdw==\r\nConnection: close\r\n\r\n{body}"
            ),
        );
        assert_eq!(body.len(), 28);
    }

    #[test]
    fn a_204_ends_at_its_head_on_a_connection_kept_open() {
        let api = LocalApi::with_root(&fixture("root.pem")).unwrap();
        let (port, _) = serve_held("HTTP/1.1 204 No Content\r\nConnection: keep-alive\r\n\r\n", SLOW);
        let start = Instant::now();
        let r =
            api.patch(port, "/lol-champ-select/v1/session/my-selection", Some("pw"), "{}", QUICK).unwrap();
        assert_eq!((r.status, r.body.len()), (204, 0));
        assert!(start.elapsed() < QUICK / 3, "{:?}", start.elapsed());
    }

    #[test]
    fn a_304_ends_at_its_head_on_a_connection_kept_open() {
        let api = LocalApi::with_root(&fixture("root.pem")).unwrap();
        let (port, _) = serve_held("HTTP/1.1 304 Not Modified\r\nContent-Length: 12\r\n\r\n", SLOW);
        let start = Instant::now();
        let r = api.get(port, "/x", Some("pw"), QUICK).unwrap();
        assert_eq!((r.status, r.body.len()), (304, 0));
        assert!(start.elapsed() < QUICK / 3, "{:?}", start.elapsed());
    }

    #[test]
    fn a_200_ends_at_its_content_length_on_a_connection_kept_open() {
        let api = LocalApi::with_root(&fixture("root.pem")).unwrap();
        let (port, _) =
            serve_held("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: keep-alive\r\n\r\nok", SLOW);
        let start = Instant::now();
        let r = api.get(port, "/x", Some("pw"), QUICK).unwrap();
        assert_eq!((r.status, r.text().as_str()), (200, "ok"));
        assert!(start.elapsed() < QUICK / 3, "{:?}", start.elapsed());
    }

    #[test]
    fn patch_refuses_a_server_whose_certificate_the_root_didnt_sign() {
        let api = LocalApi::with_root(&fixture("root.pem")).unwrap();
        let (port, _) = serve("leaf-impostor.pem", true, "HTTP/1.1 204 No Content\r\n\r\n");
        let err = api.patch(port, "/x", Some("secret-pw"), "{}", SLOW).unwrap_err();
        // First, so the next message can print the error.
        assert!(!err.contains("secret-pw"), "the error holds the password");
        assert!(err.starts_with(&format!("127.0.0.1:{port}/x: ")), "{err}");
    }

    #[test]
    fn gets_over_tls_with_basic_auth() {
        let api = LocalApi::with_root(&fixture("root.pem")).unwrap();
        for (cert, tls13) in
            [("leaf-v1-sha1.pem", true), ("leaf-v1-sha1.pem", false), ("leaf-v3-sha256.pem", true)]
        {
            let (port, request) = serve(cert, tls13, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
            let r = api.get(port, "/lol-gameflow/v1/session", Some("pw"), SLOW).unwrap();
            assert_eq!((r.status, r.text().as_str()), (200, "ok"), "{cert} tls13={tls13}");
            let request = request.recv().unwrap();
            assert!(
                request.starts_with("GET /lol-gameflow/v1/session HTTP/1.1\r\n"),
                "{}",
                hide_auth(&request)
            );
            let shown = hide_auth(&request);
            assert!(
                request.contains("Authorization: Basic cmlvdDpwdw==\r\n"),
                "not the fixture's Basic auth: {shown}"
            );
        }
        let (port, request) =
            serve("leaf-v3-sha256.pem", true, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        api.get(port, "/liveclientdata/allgamedata", None, SLOW).unwrap();
        assert!(!request.recv().unwrap().contains("Authorization"));
    }

    #[test]
    fn refuses_a_server_whose_certificate_the_root_didnt_sign() {
        let api = LocalApi::with_root(&fixture("root.pem")).unwrap();
        let (port, _) = serve("leaf-impostor.pem", true, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
        let err = api.get(port, "/x", Some("secret-pw"), SLOW).unwrap_err();
        // First, so the next message can print the error.
        assert!(!err.contains("secret-pw"), "the error holds the password");
        assert!(err.starts_with(&format!("127.0.0.1:{port}/x: ")), "{err}");
        assert!(err.contains(&format!(": {TLS}")), "{err}");
        assert!(err.contains("isn't signed by Riot's root"), "{err}");
    }

    #[test]
    fn a_closed_port_is_an_error_naming_it() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let err = LocalApi::new().get(port, "/x", None, SLOW).unwrap_err();
        assert!(err.starts_with(&format!("127.0.0.1:{port}/x: ")), "{err}");
        assert!(err.ends_with(&format!(": {REFUSED}")), "{err}");
    }

    /// `get` gave up at QUICK's deadline, counted from `start`: not before it, nor long after.
    fn assert_timed_out(start: Instant, r: Result<Response, String>) {
        let took = start.elapsed();
        // Wide for busy shared machines, where a socket's timeout can fire late and the thread
        // then wait for a CPU. A request that ran on would take 2 s or more.
        assert!(took < QUICK + Duration::from_millis(600), "took {took:?}: {r:?}");
        assert!(took >= QUICK - Duration::from_millis(50), "took {took:?}: {r:?}");
        let err = r.unwrap_err();
        assert!(err.ends_with(": timed out after 750 ms"), "{err}");
    }

    #[test]
    fn a_port_that_takes_the_connection_but_never_answers_fails_by_the_deadline() {
        // The system takes connections for a listener that never accepts, and nothing comes back.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let api = LocalApi::new();
        let start = Instant::now();
        let r = api.get(port, "/liveclientdata/allgamedata", None, QUICK);
        assert_timed_out(start, r);
        drop(listener);
    }

    #[test]
    fn a_server_that_dribbles_its_answer_fails_at_the_deadline() {
        let api = LocalApi::with_root(&fixture("root.pem")).unwrap();
        // A byte every 200 ms: each read gets one in good time, but the whole answer takes 8 s.
        let reply = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
        let (port, _) =
            serve_paced("leaf-v3-sha256.pem", true, reply, Some(Duration::from_millis(200)), None);
        let start = Instant::now();
        let r = api.get(port, "/lol-gameflow/v1/session", Some("pw"), QUICK);
        assert_timed_out(start, r);
    }
}
