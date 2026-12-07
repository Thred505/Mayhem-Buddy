//! Downloads sit behind a trait, so tests can stand in for GitHub.

use std::io::{Read, Write};
use std::time::Duration;
use ureq::config::ConfigBuilder;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::typestate::AgentScope;

/// What the launcher asks of the network.
pub trait Net: Sync {
    /// A small file's body, refused past `cap` bytes.
    fn get(&self, url: &str, cap: u64) -> Result<Vec<u8>, String>;

    /// A big file, written to `out` as it comes and refused past `cap` bytes. `progress` hears the
    /// bytes so far after each piece and returns false to stop. The total on success.
    fn download(
        &self,
        url: &str,
        cap: u64,
        out: &mut dyn Write,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> Result<u64, String>;
}

/// Said when `progress` asked to stop.
pub const STOPPED: &str = "stopped";

/// The network as it is: HTTPS to GitHub.
pub struct Http {
    check: ureq::Agent,
    download: ureq::Agent,
}

impl Http {
    /// An HTTP client with the launcher's timeouts.
    pub fn new() -> Http {
        Http {
            // The check runs before the app starts: offline costs at most this.
            check: agent(|b| b.timeout_global(Some(Duration::from_secs(5)))),
            // As the app's downloads: a server that goes quiet for 30 s is dropped, however big the
            // file; a slow one that keeps sending has 10 minutes.
            download: agent(|b| {
                b.timeout_resolve(Some(Duration::from_secs(10)))
                    .timeout_connect(Some(Duration::from_secs(10)))
                    .timeout_recv_response(Some(Duration::from_secs(30)))
                    .timeout_per_read(Some(Duration::from_secs(30)))
                    .timeout_recv_body(Some(Duration::from_secs(600)))
            }),
        }
    }
}

/// An HTTPS-only agent that trusts Windows' certificate store, with `timeouts` set.
fn agent(timeouts: impl FnOnce(ConfigBuilder<AgentScope>) -> ConfigBuilder<AgentScope>) -> ureq::Agent {
    let builder = ureq::Agent::config_builder()
        .https_only(true)
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .user_agent(concat!("Augur-launcher/", env!("CARGO_PKG_VERSION")));
    timeouts(builder).build().into()
}

impl Default for Http {
    fn default() -> Self {
        Http::new()
    }
}

impl Net for Http {
    fn get(&self, url: &str, cap: u64) -> Result<Vec<u8>, String> {
        let mut res = self.check.get(url).call().map_err(|e| format!("{url}: {e}"))?;
        res.body_mut().with_config().limit(cap).read_to_vec().map_err(|e| format!("{url}: {e}"))
    }

    fn download(
        &self,
        url: &str,
        cap: u64,
        out: &mut dyn Write,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> Result<u64, String> {
        let mut res = self.download.get(url).call().map_err(|e| format!("{url}: {e}"))?;
        let mut body = res.body_mut().with_config().limit(cap).reader();
        let mut piece = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = body.read(&mut piece).map_err(|e| format!("{url}: {e}"))?;
            if n == 0 {
                return Ok(total);
            }
            out.write_all(&piece[..n]).map_err(|e| format!("writing the download: {e}"))?;
            total += n as u64;
            if !progress(total) {
                return Err(STOPPED.into());
            }
        }
    }
}
