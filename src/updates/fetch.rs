//! The one place the app uses the network.

use std::sync::Arc;
use std::time::Duration;

/// Get a URL: the status and the body.
pub trait Fetcher: Send + Sync {
    fn get(&self, url: &str) -> Result<(u16, Vec<u8>), String>;
}

/// The largest answer that is read.
pub const MAX_BODY: u64 = 4 * 1024 * 1024;

/// HTTPS only (redirects too), 20 seconds, [`MAX_BODY`], no cookies, and a
/// `User-Agent` that says nothing about the user or the Mac.
pub struct HttpFetcher {
    agent: ureq::Agent,
}

impl HttpFetcher {
    pub fn new() -> Arc<HttpFetcher> {
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(20)))
            .user_agent("maccleanup")
            .max_redirects(5)
            .build()
            .into();
        Arc::new(HttpFetcher { agent })
    }
}

impl Fetcher for HttpFetcher {
    fn get(&self, url: &str) -> Result<(u16, Vec<u8>), String> {
        let mut answer = self.agent.get(url).call().map_err(|e| e.to_string())?;
        let status = answer.status().as_u16();
        let body = answer
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        Ok((status, body))
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use std::sync::Mutex;

    /// Answers by URL fragment, and remembers what was asked.
    #[derive(Default)]
    pub struct FakeFetcher {
        answers: Vec<(String, u16, Vec<u8>)>,
        pub asked: Mutex<Vec<String>>,
    }

    impl FakeFetcher {
        pub fn answering(mut self, part: &str, status: u16, body: &[u8]) -> FakeFetcher {
            self.answers.push((part.into(), status, body.into()));
            self
        }
    }

    impl Fetcher for FakeFetcher {
        fn get(&self, url: &str) -> Result<(u16, Vec<u8>), String> {
            self.asked.lock().unwrap().push(url.to_string());
            let found = self.answers.iter().find(|a| url.contains(&a.0));
            found
                .map(|a| (a.1, a.2.clone()))
                .ok_or_else(|| "no route".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_http_url() {
        // Refused before any connection is made.
        assert!(HttpFetcher::new().get("http://example.invalid/x").is_err());
    }

    /// Run by hand (`cargo test -- --ignored real_https`): it uses the network.
    #[test]
    #[ignore]
    fn real_https_works() {
        let url = "https://itunes.apple.com/lookup?bundleId=com.apple.Pages&country=US";
        let (status, body) = HttpFetcher::new().get(url).unwrap();
        assert_eq!(status, 200);
        assert!(body.starts_with(b"\n") || body.starts_with(b"{"));
    }
}
