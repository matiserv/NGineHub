//! Optional local Chroma demo support. An origin grants access only to
//! lighting. No wildcard, null/file origin, credentials or LAN clients.
use super::*;

pub(super) fn configured() -> Option<String> {
    let origin = std::env::var("NGINE_CHROMA_WEB_ORIGIN").ok()?;
    valid(&origin).then_some(origin)
}

fn valid(value: &str) -> bool {
    let Some((scheme, addr)) = value.split_once("://") else {
        return false;
    };
    let Some((host, port)) = addr.split_once(':') else {
        return false;
    };
    matches!(scheme, "http" | "https")
        && matches!(host, "localhost" | "127.0.0.1")
        && port
            .parse::<u16>()
            .is_ok_and(|n| n != 0 && n.to_string() == port)
}

pub(super) fn headers(origin: &str) -> [(&'static str, &str); 4] {
    [
        ("Access-Control-Allow-Origin", origin),
        (
            "Access-Control-Allow-Methods",
            "GET, POST, PUT, DELETE, OPTIONS",
        ),
        ("Access-Control-Allow-Headers", "Content-Type"),
        ("Vary", "Origin"),
    ]
}

pub(super) fn check<'a>(allowed: Option<&'a str>, request: &Request) -> Result<Option<&'a str>> {
    let mut origins = request.headers().iter().filter(|h| h.field.equiv("Origin"));
    let Some(origin) = origins.next() else {
        return Ok(None);
    };
    ensure!(
        origins.next().is_none() && allowed == Some(origin.value.as_str()),
        "browser origin denied"
    );
    Ok(allowed)
}

#[test]
fn only_an_explicit_local_application_can_be_selected() {
    for name in ["http://localhost:3000", "https://127.0.0.1:8080"] {
        assert!(valid(name));
    }
    for name in [
        "null",
        "*",
        "file://localhost:12",
        "https://localhost:0",
        "https://localhost:80/",
        "http://127.0.0.1:1234@other.invalid",
        "http://localhost.invalid:4000",
        "https://localhost:42\r\nInjected: true",
    ] {
        assert!(!valid(name));
    }
}
