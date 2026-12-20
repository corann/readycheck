//! Minimal HTTP endpoint for Kubernetes probes.
//!
//! - `GET /livez`: the process and its async runtime respond.
//! - `GET /readyz`: connected to the Discord gateway and the database answers.
//!
//! Hand-rolled on a TCP listener to avoid pulling in a web framework for two routes.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::Duration;

use poise::serenity_prelude as serenity;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::app::{App, Data};

const READ_TIMEOUT: Duration = Duration::from_secs(2);
const DB_TIMEOUT: Duration = Duration::from_secs(2);

/// Track the gateway connection from Discord events.
pub fn on_event(app: &App, event: &serenity::FullEvent) {
    let connected = match event {
        serenity::FullEvent::Ready { .. } | serenity::FullEvent::Resume { .. } => true,
        serenity::FullEvent::ShardStageUpdate { event } => {
            event.new == serenity::ConnectionStage::Connected
        }
        _ => return,
    };
    let was = app.gateway_connected.swap(connected, Ordering::Relaxed);
    if was != connected {
        tracing::info!(connected, "discord gateway state changed");
    }
}

/// Serve the probe endpoints until the process exits.
pub async fn serve(addr: SocketAddr, app: Data) -> anyhow::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    tracing::info!(%addr, "health endpoint listening");
    loop {
        let (stream, _) = match listener.accept().await {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(error = %e, "health accept failed");
                continue;
            }
        };
        let app = app.clone();
        tokio::spawn(async move {
            if let Err(e) = handle(stream, &app).await {
                tracing::debug!(error = %e, "health request failed");
            }
        });
    }
}

async fn handle(mut stream: TcpStream, app: &App) -> std::io::Result<()> {
    let mut buf = [0u8; 1024];
    let n = match tokio::time::timeout(READ_TIMEOUT, stream.read(&mut buf)).await {
        Ok(read) => read?,
        Err(_) => return Ok(()),
    };
    let request = String::from_utf8_lossy(&buf[..n]);
    let (status, body) = match route(&request) {
        Route::Live => (200, "ok".to_owned()),
        Route::Ready => match readiness(app).await {
            Ok(()) => (200, "ready".to_owned()),
            Err(why) => (503, why),
        },
        Route::NotFound => (404, "not found".to_owned()),
        Route::BadMethod => (405, "method not allowed".to_owned()),
    };
    stream.write_all(response(status, &body).as_bytes()).await?;
    stream.shutdown().await
}

async fn readiness(app: &App) -> Result<(), String> {
    if !app.gateway_connected.load(Ordering::Relaxed) {
        return Err("discord gateway not connected".to_owned());
    }
    match tokio::time::timeout(DB_TIMEOUT, app.store.ping()).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(format!("database error: {e}")),
        Err(_) => Err("database timeout".to_owned()),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Route {
    Live,
    Ready,
    NotFound,
    BadMethod,
}

/// Route by the request line, e.g. `GET /readyz HTTP/1.1`.
fn route(request: &str) -> Route {
    let mut parts = request.lines().next().unwrap_or("").split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    if method != "GET" && method != "HEAD" {
        return Route::BadMethod;
    }
    match target.split('?').next().unwrap_or("") {
        "/livez" | "/healthz" => Route::Live,
        "/readyz" => Route::Ready,
        _ => Route::NotFound,
    }
}

fn response(status: u16, body: &str) -> String {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Service Unavailable",
    };
    format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes() {
        assert_eq!(route("GET /livez HTTP/1.1\r\nHost: x\r\n\r\n"), Route::Live);
        assert_eq!(route("GET /healthz HTTP/1.1\r\n"), Route::Live);
        assert_eq!(route("GET /readyz?verbose=1 HTTP/1.1\r\n"), Route::Ready);
        assert_eq!(route("GET / HTTP/1.1\r\n"), Route::NotFound);
        assert_eq!(route("POST /livez HTTP/1.1\r\n"), Route::BadMethod);
        assert_eq!(route(""), Route::BadMethod);
    }

    #[test]
    fn renders_response() {
        let r = response(503, "database timeout");
        assert!(r.starts_with("HTTP/1.1 503 Service Unavailable\r\n"));
        assert!(r.contains("Content-Length: 16\r\n"));
        assert!(r.ends_with("\r\n\r\ndatabase timeout"));
    }
}
