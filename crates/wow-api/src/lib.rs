//! HTTP clients for Raider.IO and the Blizzard World of Warcraft API.

pub mod blizzard;
pub mod raiderio;
pub mod wago;

use std::time::Duration;

/// Generic User-Agent sent with every request. Contains no personal data.
pub const USER_AGENT: &str = concat!("readycheck-bot/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("character not found")]
    NotFound,
    #[error("rate limited by {0}")]
    RateLimited(&'static str),
    #[error("unexpected status {status} from {api}")]
    Status { api: &'static str, status: u16 },
    #[error("invalid url: {0}")]
    Url(String),
    #[error("invalid data from {api}: {message}")]
    Data { api: &'static str, message: String },
}

pub type Result<T> = std::result::Result<T, Error>;

/// How often a rate-limited request is repeated.
const MAX_RETRIES: u32 = 2;
/// Wait this long after a 429 without `Retry-After` (doubled for the second retry).
const DEFAULT_BACKOFF: Duration = Duration::from_secs(5);
/// Longer waits are not worth it: give up and let the next sync try again.
const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// Send a request; on HTTP 429 wait as long as the API asks for and try again.
pub(crate) async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response> {
    let mut attempt = 0;
    loop {
        let Some(copy) = request.try_clone() else {
            // Streaming bodies cannot be repeated (not used here).
            return Ok(request.send().await?);
        };
        let resp = copy.send().await?;
        if resp.status().as_u16() != 429 || attempt >= MAX_RETRIES {
            return Ok(resp);
        }
        let wait = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok()?.trim().parse().ok())
            .map_or(DEFAULT_BACKOFF * 2u32.pow(attempt), Duration::from_secs);
        if wait > MAX_BACKOFF {
            return Ok(resp);
        }
        tokio::time::sleep(wait).await;
        attempt += 1;
    }
}

/// Map non-success status codes to errors. `not_found` lists statuses meaning "no such character".
pub(crate) fn check_status(
    api: &'static str,
    resp: reqwest::Response,
    not_found: &[u16],
) -> Result<reqwest::Response> {
    let status = resp.status();
    if status.is_success() {
        Ok(resp)
    } else if not_found.contains(&status.as_u16()) {
        Err(Error::NotFound)
    } else if status.as_u16() == 429 {
        Err(Error::RateLimited(api))
    } else {
        Err(Error::Status {
            api,
            status: status.as_u16(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;

    /// A server that answers one connection per response, in order. Returns its URL.
    fn serve(responses: Vec<&'static str>) -> (String, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            for head in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.read(&mut [0; 2048]).unwrap();
                write!(
                    stream,
                    "HTTP/1.1 {head}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            }
        });
        (url, handle)
    }

    async fn status_of(responses: Vec<&'static str>) -> u16 {
        let (url, server) = serve(responses);
        let resp = send(reqwest::Client::new().get(url)).await.unwrap();
        server.join().unwrap(); // every response was requested
        resp.status().as_u16()
    }

    #[tokio::test]
    async fn retries_when_rate_limited() {
        const LIMITED: &str = "429 Too Many Requests\r\nRetry-After: 0";
        assert_eq!(status_of(vec![LIMITED, "200 OK"]).await, 200);
        assert_eq!(status_of(vec![LIMITED; 3]).await, 429, "gives up");
        let long = "429 Too Many Requests\r\nRetry-After: 3600";
        assert_eq!(status_of(vec![long]).await, 429, "too long to wait");
        assert_eq!(status_of(vec!["500 Oops"]).await, 500, "no retry");
    }
}
