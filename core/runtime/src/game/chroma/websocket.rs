//! One Chroma session per connection. Unlike REST, there is no lease to
//! renew by JSON commands and no URL for storing or activating effect IDs.
//! <https://assets.razerzone.com/dev_portal/websocket/html/pages.html>
use super::{Input, Payload, Session, Surface};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

#[derive(Default)]
pub struct WebSocket {
    session: Option<(u64, Session)>,
}

fn stream_id() -> Result<u64> {
    // The top bit separates these streams from both REST listeners. The low
    // word stays unique across concurrent connections even if a nonce repeats.
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let nonce = getrandom::u32().map_err(std::io::Error::other)? & 0x3fff_ffff;
    let sequence = NEXT
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
        .map_err(|_| anyhow::anyhow!("Chroma stream ID limit"))?;
    Ok((1 << 63) | (u64::from(nonce) << 32) | u64::from(sequence))
}

fn application(body: &Value, now: Instant) -> Result<Session> {
    let text = |value: Option<&Value>, limit| {
        value.is_none_or(|v| v.as_str().is_some_and(|s| s.chars().count() <= limit))
    };
    ensure!(
        body.get("device_supported").is_some()
            && body.get("endpoint").is_none()
            && body.get("effect").is_none()
            && body.get("effects").is_none()
            && text(body.get("description"), 256),
        "expected Chroma application information"
    );
    if let Some(author) = body.get("author") {
        ensure!(
            author.is_object() && text(author.get("name"), 64) && text(author.get("contact"), 64),
            "invalid Chroma author"
        );
    }
    Session::new(body, now)
}

impl WebSocket {
    /// Accept one decoded JSON message. Registration alone never takes over RGB.
    pub fn request(&mut self, body: &Value, now: Instant) -> Result<(Value, Option<Input>)> {
        let Some((stream, session)) = &mut self.session else {
            let session = application(body, now)?;
            self.session = Some((stream_id()?, session));
            return Ok((json!({"result": 0}), None));
        };
        ensure!(body.get("title").is_none(), "Chroma already initialized");
        let name = body["endpoint"]
            .as_str()
            .context("missing Chroma endpoint")?;
        // The specific-device example uses a bare GUID. Desktop uses devid=GUID.
        let surface = if name.len() == 36 {
            Surface::device(name)?
        } else {
            Surface::endpoint(name)?
        };
        let payload = session.activate(surface.effect(body)?);
        Ok((json!({"result": 0}), Some(session.input(*stream, payload))))
    }

    /// A transport liveness check can extend the router lease for a static
    /// effect without synthesizing another frame or activating an idle client.
    pub fn heartbeat(&self) -> Option<Input> {
        let (stream, session) = self.session.as_ref()?;
        session.primary?;
        Some(session.input(*stream, Payload::Heartbeat))
    }

    pub fn close(&mut self) -> Option<Input> {
        let (stream, session) = self.session.take()?;
        Some(session.input(stream, Payload::Stop))
    }
}

#[cfg(test)]
mod tests;
