//! Account sign-in helpers.
//!
//! AniList uses the documented Auth Pin page (implicit grant; no PKCE, no secret).
//! MAL uses authorization code + PKCE over a loopback listener.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use kurose_sync::{
    AuthGrant, HttpJson, LoginFlow, MalOAuth, MalTokens, OAuthConfig, PkcePair,
};

pub fn anilist_pin_url(client_id: &str) -> String {
    OAuthConfig::anilist_pin_url(client_id)
}

pub fn open_browser(url: &str) -> Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .context("could not launch the default browser")?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .context("could not launch the default browser")?;
    }
    Ok(())
}

/// Run the MAL PKCE flow: open the browser, accept one loopback callback, exchange.
pub fn mal_pkce_login(client_id: &str, redirect_uri: &str) -> Result<MalTokens> {
    if client_id.trim().is_empty() {
        return Err(anyhow!(
            "set a MyAnimeList client id in Settings first (it is a public client id)"
        ));
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).context("bind loopback listener")?;
    let port = listener.local_addr()?.port();
    let redirect = if redirect_uri.contains("{port}") {
        redirect_uri.replace("{port}", &port.to_string())
    } else {
        format!("http://127.0.0.1:{port}/callback")
    };

    let config = OAuthConfig::public_client_code(
        client_id,
        kurose_sync::mal::MAL_AUTHORIZE_ENDPOINT,
        &redirect,
        &["read", "write"],
    );
    let flow = LoginFlow::start(config).context("start MAL login")?;
    open_browser(flow.authorize_url())?;

    listener
        .set_nonblocking(false)
        .context("configure loopback listener")?;
    let (mut stream, _) = listener
        .accept()
        .context("no browser callback arrived for MAL sign-in")?;
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    let mut buffer = [0u8; 8192];
    let read = stream.read(&mut buffer).unwrap_or(0);
    let request = String::from_utf8_lossy(&buffer[..read]);
    let target = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .ok_or_else(|| anyhow!("malformed callback request"))?;

    let response = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<!doctype html><html><body style=\"font-family:system-ui;background:#101014;color:#eee;padding:3rem\"><h2>Kurose</h2><p>MyAnimeList sign-in complete. You can close this tab.</p></body></html>";
    let _ = stream.write_all(response.as_bytes());

    let callback = format!("http://127.0.0.1:{port}{target}");
    let grant = flow.complete(&callback)?;
    let (code, verifier) = match grant {
        AuthGrant::Code {
            code,
            code_verifier,
            ..
        } => (code, code_verifier),
        AuthGrant::Token(_) => return Err(anyhow!("MAL returned an implicit token unexpectedly")),
    };
    let http = HttpJson::new()?;
    let oauth = MalOAuth::new(client_id, redirect);
    oauth.exchange_code(&http, &code, &verifier)
}

/// Generate a fresh PKCE pair + state for MAL and return (authorize URL, pair, state,
/// redirect URI). Used by tests and by the manual fallback UI.
pub fn mal_authorize_preview(client_id: &str, redirect_uri: &str) -> Result<(String, String)> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    drop(listener);
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let pkce = PkcePair::generate()?;
    let config = OAuthConfig::public_client_code(
        client_id,
        kurose_sync::mal::MAL_AUTHORIZE_ENDPOINT,
        &redirect,
        &["read", "write"],
    );
    let flow = LoginFlow::start(config)?;
    let _ = redirect_uri;
    Ok((
        flow.authorize_url().to_string(),
        pkce.verifier().to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anilist_pin_url_is_the_documented_one() {
        assert_eq!(
            anilist_pin_url("14959"),
            "https://anilist.co/api/v2/oauth/pin/14959"
        );
    }
}
