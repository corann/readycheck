//! HTTP clients for Raider.IO and the Blizzard World of Warcraft API.

pub mod blizzard;
pub mod raiderio;
pub mod wago;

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
