//! Downloads sit behind a trait, so tests can stand in for the network.

use std::time::Duration;

pub trait Fetch {
    /// The response body, or an error naming the URL. Non-2xx responses are errors.
    fn get(&self, url: &str) -> Result<Vec<u8>, String>;
}

/// Bodies above this are refused. The largest file Augur reads is the 32 MB string table.
const MAX_BODY: u64 = 64 * 1024 * 1024;

pub struct Http {
    agent: ureq::Agent,
}

impl Http {
    pub fn new() -> Http {
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(120)))
            .user_agent(concat!("Augur/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Http { agent }
    }
}

impl Default for Http {
    fn default() -> Self {
        Http::new()
    }
}

impl Fetch for Http {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        let mut res = self.agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
        res.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(|e| format!("{url}: {e}"))
    }
}

pub fn text(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))
}
