//! The HTTP client the updater talks to its update provider with.
//!
//! The client is blocking; callers run it on a blocking thread.

use serde_json::Value as Json;
use std::io::Read;

/// A response body and, if the server said, its length in bytes.
pub struct Download {
    pub content_length: Option<u64>,
    pub body: Box<dyn Read + Send>,
}

pub trait HttpClient: Send + Sync {
    /// Fetches `url`. A status outside 2xx is the error `"<status> - <reason>"`.
    fn get(&self, url: &str) -> Result<Download, String>;

    /// Fetches `url` and parses the body as JSON. A body that is not JSON is
    /// returned as a JSON string.
    fn get_json(&self, url: &str) -> Result<Json, String> {
        let mut text = String::new();
        self.get(url)?
            .body
            .read_to_string(&mut text)
            .map_err(|e| e.to_string())?;
        Ok(serde_json::from_str(&text).unwrap_or(Json::String(text)))
    }
}

/// The client used outside of tests.
pub fn system_client() -> std::sync::Arc<dyn HttpClient> {
    std::sync::Arc::new(SystemHttpClient)
}

pub struct SystemHttpClient;

#[cfg(feature = "updater")]
impl HttpClient for SystemHttpClient {
    fn get(&self, url: &str) -> Result<Download, String> {
        let user_agent = format!("valetudo-rs/{}", crate::tools::valetudo_version());
        // Statuses are judged here, to report them with their reason phrase.
        #[expect(
            deprecated,
            reason = "ring is chosen for its size; that it has no post-quantum key exchange is accepted"
        )]
        let provider = rustls::crypto::ring::default_provider();
        let tls = ureq::tls::TlsConfig::builder()
            .unversioned_rustls_crypto_provider(std::sync::Arc::new(provider))
            .build();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .tls_config(tls)
            .build()
            .into();
        let response = agent
            .get(url)
            .header("User-Agent", &user_agent)
            .call()
            .map_err(|e| e.to_string())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!(
                "{} - {}",
                status.as_u16(),
                status.canonical_reason().unwrap_or_default()
            ));
        }
        let content_length = response
            .headers()
            .get("content-length")
            .and_then(|l| l.to_str().ok()?.parse().ok());
        Ok(Download {
            content_length,
            body: Box::new(response.into_body().into_reader()),
        })
    }
}

#[cfg(not(feature = "updater"))]
impl HttpClient for SystemHttpClient {
    fn get(&self, _url: &str) -> Result<Download, String> {
        Err("This build has no HTTPS client (cargo feature \"updater\" is off)".into())
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Serves canned bodies by URL and records what was asked for.
    #[derive(Default)]
    pub struct FakeHttpClient {
        responses: Mutex<HashMap<String, Result<Vec<u8>, String>>>,
        pub requested: Mutex<Vec<String>>,
    }

    impl FakeHttpClient {
        pub fn respond(&self, url: &str, body: impl Into<Vec<u8>>) {
            self.responses
                .lock()
                .unwrap()
                .insert(url.to_string(), Ok(body.into()));
        }

        pub fn fail(&self, url: &str, error: &str) {
            self.responses
                .lock()
                .unwrap()
                .insert(url.to_string(), Err(error.to_string()));
        }
    }

    impl HttpClient for FakeHttpClient {
        fn get(&self, url: &str) -> Result<Download, String> {
            self.requested.lock().unwrap().push(url.to_string());
            match self.responses.lock().unwrap().get(url) {
                Some(Ok(body)) => Ok(Download {
                    content_length: Some(body.len() as u64),
                    body: Box::new(std::io::Cursor::new(body.clone())),
                }),
                Some(Err(e)) => Err(e.clone()),
                None => Err("404 - Not Found".into()),
            }
        }
    }

    #[test]
    fn json_is_parsed_and_other_text_kept() {
        let client = FakeHttpClient::default();
        client.respond("a", r#"{"x": 1}"#);
        client.respond("b", "plain");
        assert_eq!(client.get_json("a"), Ok(serde_json::json!({"x": 1})));
        assert_eq!(client.get_json("b"), Ok(Json::String("plain".into())));
        assert_eq!(client.get_json("c"), Err("404 - Not Found".into()));
    }

    /// A one-connection-at-a-time HTTP server on a local port.
    #[cfg(feature = "updater")]
    fn local_server() -> u16 {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut request = String::new();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok() && line != "\r\n" && !line.is_empty() {
                    request.push_str(&line);
                    line.clear();
                }
                let agent_ok = request.to_lowercase().contains("user-agent: valetudo-rs/");
                let response = match request.split_whitespace().nth(1) {
                    Some("/json") if agent_ok => {
                        "HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\n{\"x\": 1}"
                    }
                    Some("/moved") => {
                        "HTTP/1.1 302 Found\r\nLocation: /json\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    }
                    _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope",
                };
                let _ = stream.write_all(response.as_bytes());
            }
        });
        port
    }

    #[cfg(feature = "updater")]
    #[test]
    fn system_client_speaks_http() {
        let base = format!("http://127.0.0.1:{}", local_server());
        let client = SystemHttpClient;
        let mut download = client.get(&format!("{base}/json")).unwrap();
        assert_eq!(download.content_length, Some(8));
        let mut body = String::new();
        download.body.read_to_string(&mut body).unwrap();
        assert_eq!(body, "{\"x\": 1}");
        // Redirects are followed, as release downloads need.
        assert_eq!(
            client.get_json(&format!("{base}/moved")),
            Ok(serde_json::json!({"x": 1}))
        );
        assert_eq!(
            client.get_json(&format!("{base}/missing")),
            Err("404 - Not Found".into())
        );
    }

    /// Talks to GitHub, so it only runs when asked for:
    /// `cargo test -- --ignored system_client_speaks_https`.
    #[cfg(feature = "updater")]
    #[test]
    #[ignore = "needs internet access"]
    fn system_client_speaks_https() {
        let releases = SystemHttpClient
            .get_json(crate::updater::provider::GithubValetudoUpdateProvider::RELEASES_URL)
            .unwrap();
        assert!(releases.as_array().is_some_and(|r| !r.is_empty()));
    }
}
