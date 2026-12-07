//! ClamAV 1.4 LTS client (clamd INSTREAM over TCP on localhost).
//!
//! Fail-closed per Architecture V1.4: if the scanner is down, slow, or replies
//! with anything other than a clean verdict, the upload is refused.

use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

const CHUNK: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanVerdict {
    Clean,
    Infected(String),
}

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("virus scanner unavailable: {0}")]
    Unavailable(String),
    #[error("virus scanner timed out")]
    Timeout,
    #[error("unexpected scanner reply: {0}")]
    BadReply(String),
}

fn io(e: std::io::Error) -> ScanError {
    ScanError::Unavailable(e.to_string())
}

#[derive(Debug, Clone)]
pub struct ClamAvClient {
    addr: String,
    timeout: Duration,
}

impl ClamAvClient {
    /// `addr` is host:port of clamd, normally `127.0.0.1:3310`.
    pub fn new(addr: impl Into<String>, timeout: Duration) -> Self {
        Self { addr: addr.into(), timeout }
    }

    /// `CLAMAV_ADDR` (default `127.0.0.1:3310`), `CLAMAV_TIMEOUT_SECS` (default 30).
    pub fn from_env() -> Self {
        let addr = std::env::var("CLAMAV_ADDR").unwrap_or_else(|_| "127.0.0.1:3310".to_string());
        let secs = std::env::var("CLAMAV_TIMEOUT_SECS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(30);
        Self::new(addr, Duration::from_secs(secs))
    }

    async fn round_trip(&self, payload: &[u8], body: Option<&[u8]>) -> Result<String, ScanError> {
        let fut = async {
            let mut s = TcpStream::connect(&self.addr).await.map_err(io)?;
            s.write_all(payload).await.map_err(io)?;
            if let Some(data) = body {
                for chunk in data.chunks(CHUNK) {
                    let len = u32::try_from(chunk.len()).map_err(|e| ScanError::Unavailable(e.to_string()))?;
                    s.write_all(&len.to_be_bytes()).await.map_err(io)?;
                    s.write_all(chunk).await.map_err(io)?;
                }
                s.write_all(&0u32.to_be_bytes()).await.map_err(io)?;
            }
            let mut buf = Vec::new();
            s.read_to_end(&mut buf).await.map_err(io)?;
            Ok::<_, ScanError>(String::from_utf8_lossy(&buf).into_owned())
        };
        timeout(self.timeout, fut).await.map_err(|_| ScanError::Timeout)?
    }

    /// Liveness probe used by /readyz.
    pub async fn ping(&self) -> Result<(), ScanError> {
        let reply = self.round_trip(b"zPING\0", None).await?;
        if reply.trim_end_matches('\0').trim() == "PONG" {
            Ok(())
        } else {
            Err(ScanError::BadReply(reply))
        }
    }

    /// V-1 start-up / health self-test: the scanner must answer FOUND for the
    /// EICAR test file. A stub or a scanner without signatures fails here.
    pub async fn self_test(&self) -> Result<(), ScanError> {
        match self.scan(EICAR).await? {
            ScanVerdict::Infected(_) => Ok(()),
            ScanVerdict::Clean => Err(ScanError::BadReply("scanner answered OK for the EICAR test file".into())),
        }
    }

    /// Scan bytes with INSTREAM. Any `Err` must be treated as "refuse upload".
    pub async fn scan(&self, data: &[u8]) -> Result<ScanVerdict, ScanError> {
        let reply = self.round_trip(b"zINSTREAM\0", Some(data)).await?;
        parse_reply(&reply)
    }
}

/// The standard EICAR anti-virus test string (harmless by design).
pub const EICAR: &[u8] = b"X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*";

/// V-1: ClamAV only detects EICAR as a whole file (a hash match), so the test
/// string inside a PDF passed the scan. The app refuses it itself, wherever
/// it appears in the file.
pub fn contains_eicar(data: &[u8]) -> bool {
    data.windows(EICAR.len()).any(|w| w == EICAR)
}

/// V-1: scanned bills and slips never need active content. A PDF carrying
/// JavaScript, a launch action or an embedded file is refused before it is
/// stored. Names are matched as PDF name tokens (`/JavaScript`, `/JS`, ...).
pub fn pdf_active_content(data: &[u8]) -> Option<&'static str> {
    const BAD: [(&[u8], &str); 5] = [
        (b"/JavaScript", "JavaScript"),
        (b"/JS", "JavaScript"),
        (b"/Launch", "a launch action"),
        (b"/EmbeddedFile", "an embedded file"),
        (b"/RichMedia", "embedded media"),
    ];
    for (needle, what) in BAD {
        let mut i = 0;
        while let Some(pos) = data[i..].windows(needle.len()).position(|w| w == needle) {
            let end = i + pos + needle.len();
            // A name token ends at whitespace or a delimiter, so /JSON is not /JS.
            let next = data.get(end).copied().unwrap_or(b' ');
            if !next.is_ascii_alphanumeric() {
                return Some(what);
            }
            i = end;
        }
    }
    None
}

/// clamd replies `stream: OK` or `stream: <Signature> FOUND`; anything else
/// (including `... ERROR`, e.g. size limit exceeded) is a failure.
pub fn parse_reply(raw: &str) -> Result<ScanVerdict, ScanError> {
    let text = raw.trim_end_matches('\0').trim();
    let body = text.strip_prefix("stream:").map(str::trim).unwrap_or(text);
    if body == "OK" {
        Ok(ScanVerdict::Clean)
    } else if let Some(sig) = body.strip_suffix(" FOUND") {
        Ok(ScanVerdict::Infected(sig.trim().to_string()))
    } else {
        Err(ScanError::BadReply(text.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clean() {
        assert_eq!(parse_reply("stream: OK\0").ok(), Some(ScanVerdict::Clean));
    }

    #[test]
    fn parses_infected() {
        assert_eq!(
            parse_reply("stream: Eicar-Test-Signature FOUND\0").ok(),
            Some(ScanVerdict::Infected("Eicar-Test-Signature".into()))
        );
    }

    #[test]
    fn error_reply_is_failure() {
        assert!(parse_reply("INSTREAM size limit exceeded. ERROR\0").is_err());
    }

    #[test]
    fn eicar_inside_pdf_is_found() {
        let mut pdf = b"%PDF-1.4\n".to_vec();
        pdf.extend_from_slice(EICAR);
        pdf.extend_from_slice(b"\n%%EOF");
        assert!(contains_eicar(&pdf));
        assert!(!contains_eicar(b"%PDF-1.4 clean"));
    }

    #[test]
    fn active_content_is_found() {
        assert_eq!(pdf_active_content(b"%PDF-1.4 << /S /JavaScript /JS (app.alert(1)) >>"), Some("JavaScript"));
        assert_eq!(pdf_active_content(b"%PDF-1.4 << /Type /EmbeddedFile >>"), Some("an embedded file"));
        assert_eq!(pdf_active_content(b"%PDF-1.4 << /Type /Page /JSON 1 >>"), None);
        assert_eq!(pdf_active_content(b"%PDF-1.4 plain scan"), None);
    }

    #[tokio::test]
    async fn scanner_down_fails_closed() {
        let c = ClamAvClient::new("127.0.0.1:1", Duration::from_secs(2));
        assert!(c.scan(b"%PDF-1.4").await.is_err());
    }
}
