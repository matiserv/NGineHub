//! NGineHub's opt-in JSON input for cooperating LIGHTSYNC-style producers.
//! Each writer has a private 21×6 canvas. There is no G HUB or hardware access.
use super::{Frame, Input, Payload, Source, valid_name};
use crate::config::Rgb;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const WIDTH: usize = 21;
const HEIGHT: usize = 6;
const CELLS: usize = WIDTH * HEIGHT;
const MAX_SESSIONS: usize = 8;
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Lightsync {
    sessions: Vec<Session>,
}

struct Session {
    id: u64,
    game: String,
    last_seen: Instant,
    pixels: [Rgb; CELLS],
    saved: Option<[Rgb; CELLS]>,
}

impl Lightsync {
    /// The HTTP layer validates method, origin, content type and body size.
    pub fn request(
        &mut self,
        path: &str,
        body: &Value,
        now: Instant,
    ) -> Result<(Value, Option<Input>)> {
        let command = path
            .strip_prefix("/v1/lightsync/")
            .context("invalid path")?;
        let fields = body.as_object().context("expected a JSON object")?.len();
        self.sessions
            .retain(|s| now.saturating_duration_since(s.last_seen) < TIMEOUT);
        if command == "init" {
            let game = body["game"].as_str().context("missing game")?;
            ensure!(fields == 1 && valid_name(game), "invalid game");
            ensure!(self.sessions.len() < MAX_SESSIONS, "session limit reached");
            // JSON clients using IEEE 754 numbers must be able to echo the ID exactly.
            let id = loop {
                let id = getrandom::u64().map_err(std::io::Error::other)? >> 11;
                if id != 0 && !self.sessions.iter().any(|s| s.id == id) {
                    break id;
                }
            };
            self.sessions.push(Session {
                id,
                game: game.to_owned(),
                last_seen: now,
                pixels: [Rgb::default(); CELLS],
                saved: None,
            });
            return Ok((json!({"session": id}), None));
        }

        let id = body["session"].as_u64().context("invalid session")?;
        let index = self
            .sessions
            .iter()
            .position(|s| s.id == id)
            .context("unknown or expired session")?;
        let session = &mut self.sessions[index];
        let payload = match (command, fields) {
            ("stop", 1) => Payload::Stop,
            ("heartbeat", 1) => Payload::Heartbeat,
            ("save", 1) => {
                session.saved = Some(session.pixels);
                Payload::Heartbeat
            }
            _ => {
                // Validate the entire update before changing the canvas or renewing its lease.
                let mut next = session.pixels;
                match (command, fields) {
                    ("lighting", 2) => next.fill(percent_rgb(&body["rgb"])?),
                    ("key", 4) => {
                        let x = byte(&body["x"])? as usize;
                        let y = byte(&body["y"])? as usize;
                        ensure!(x < WIDTH && y < HEIGHT, "key outside the canvas");
                        next[y * WIDTH + x] = percent_rgb(&body["rgb"])?;
                    }
                    ("bitmap", 2) => {
                        let bytes = body["bgra"].as_array().context("expected BGRA array")?;
                        ensure!(bytes.len() == CELLS * 4, "expected 504 BGRA bytes");
                        for (pixel, bgra) in next.iter_mut().zip(bytes.as_chunks::<4>().0) {
                            let color = Rgb(byte(&bgra[2])?, byte(&bgra[1])?, byte(&bgra[0])?);
                            if byte(&bgra[3])? != 0 {
                                *pixel = color;
                            }
                        }
                    }
                    ("restore", 1) => next = session.saved.context("no saved lighting")?,
                    _ => bail!("invalid LIGHTSYNC command or fields"),
                }
                let frame = Frame::new(WIDTH, HEIGHT, next.to_vec())?;
                session.pixels = next;
                Payload::Frame(frame)
            }
        };
        session.last_seen = session.last_seen.max(now);
        let input = Input {
            source: Source::Lightsync,
            game: session.game.clone(),
            stream: id,
            payload,
        };
        if command == "stop" {
            self.sessions.swap_remove(index);
        }
        Ok((json!({}), Some(input)))
    }
}

fn byte(value: &Value) -> Result<u8> {
    value
        .as_u64()
        .and_then(|n| u8::try_from(n).ok())
        .context("expected a byte")
}

fn percent_rgb(value: &Value) -> Result<Rgb> {
    let Some([r, g, b]) = value.as_array().map(Vec::as_slice) else {
        bail!("expected an RGB triple");
    };
    let channel = |value: &Value| -> Result<u8> {
        let percent = u16::from(byte(value)?);
        ensure!(percent <= 100, "percentage outside 0..100");
        Ok(((percent * 255 + 50) / 100) as u8)
    };
    Ok(Rgb(channel(r)?, channel(g)?, channel(b)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn init(receiver: &mut Lightsync, now: Instant) -> u64 {
        let (reply, input) = receiver
            .request("/v1/lightsync/init", &json!({"game": "Wyścig"}), now)
            .unwrap();
        assert!(input.is_none());
        let id = reply["session"].as_u64().unwrap();
        assert!((1..(1 << 53)).contains(&id));
        id
    }

    fn send(receiver: &mut Lightsync, now: Instant, command: &str, body: Value) -> Payload {
        let (reply, input) = receiver
            .request(&format!("/v1/lightsync/{command}"), &body, now)
            .unwrap();
        assert_eq!(reply, json!({}));
        let input = input.unwrap();
        assert!(matches!(input.source, Source::Lightsync));
        assert_eq!(input.game, "Wyścig");
        assert_eq!(Some(input.stream), body["session"].as_u64());
        input.payload
    }

    fn frame(payload: Payload) -> Frame {
        let Payload::Frame(frame) = payload else {
            panic!("expected frame")
        };
        frame
    }

    #[test]
    fn percentages_key_bitmap_and_restore_are_session_local() {
        let mut receiver = Lightsync::default();
        let now = Instant::now();
        let a = init(&mut receiver, now);
        let b = init(&mut receiver, now);
        assert_ne!(a, b);
        let base = frame(send(
            &mut receiver,
            now,
            "lighting",
            json!({"session":a,"rgb":[0,50,100]}),
        ));
        assert_eq!(base.pixel(20, 5), Rgb(0, 128, 255));
        send(&mut receiver, now, "save", json!({"session":a}));
        let key = frame(send(
            &mut receiver,
            now,
            "key",
            json!({"session":a,"x":20,"y":5,"rgb":[100,0,0]}),
        ));
        assert_eq!(key.pixel(20, 5), Rgb(255, 0, 0));
        let mut bytes = vec![0u8; 504];
        bytes[84..88].copy_from_slice(&[11, 22, 33, 255]);
        let update = frame(send(
            &mut receiver,
            now,
            "bitmap",
            json!({"session":a,"bgra":bytes}),
        ));
        assert_eq!(update.pixel(0, 1), Rgb(33, 22, 11));
        assert_eq!(update.pixel(1, 0), Rgb(0, 128, 255));
        assert_eq!(update.pixel(20, 5), Rgb(255, 0, 0));
        let other = frame(send(
            &mut receiver,
            now,
            "bitmap",
            json!({"session":b,"bgra":bytes}),
        ));
        assert_eq!(other.pixel(20, 5), Rgb::default());
        assert!(
            receiver
                .request("/v1/lightsync/restore", &json!({"session":b}), now)
                .is_err()
        );
        assert_eq!(
            frame(send(&mut receiver, now, "restore", json!({"session":a}))),
            base
        );
    }

    #[test]
    fn a_bad_update_cannot_partially_overwrite_or_extend_a_session() {
        let mut receiver = Lightsync::default();
        let now = Instant::now();
        let id = init(&mut receiver, now);
        let mut invalid = vec![255; 504];
        invalid[503] = -1;
        assert!(
            receiver
                .request(
                    "/v1/lightsync/bitmap",
                    &json!({"session":id,"bgra":invalid}),
                    now
                )
                .is_err()
        );
        let actual = frame(send(
            &mut receiver,
            now,
            "key",
            json!({"session":id,"x":1,"y":1,"rgb":[0,0,0]}),
        ));
        assert_eq!(actual.pixel(0, 0), Rgb::default());
        for (command, body) in [
            ("key", json!({"session":id,"x":21,"y":0,"rgb":[0,0,0]})),
            ("key", json!({"session":id,"x":0,"y":6,"rgb":[0,0,0]})),
            ("lighting", json!({"session":id,"rgb":[0,0,101]})),
            ("lighting", json!({"session":id,"rgb":[false,0,0]})),
            ("lighting", json!({"session":id,"rgb":[1,2]})),
            ("bitmap", json!({"session":id,"bgra":vec![0;503]})),
            ("bitmap", json!({"session":id,"bgra":vec![0;505]})),
            ("stop", json!({"session":id,"extra":false})),
            ("unknown", json!({"session":id})),
        ] {
            assert!(
                receiver
                    .request(
                        &format!("/v1/lightsync/{command}"),
                        &body,
                        now + Duration::from_secs(4)
                    )
                    .is_err()
            );
        }
        assert!(
            receiver
                .request(
                    "/v1/lightsync/heartbeat",
                    &json!({"session":id}),
                    now + TIMEOUT
                )
                .is_err()
        );
    }

    #[test]
    fn bounded_sessions_expire_or_end_explicitly() {
        let mut receiver = Lightsync::default();
        let now = Instant::now();
        let path = "/v1/lightsync/init";
        for game in ["", " ", ".EXE", "a\0b", &"é".repeat(65)] {
            assert!(receiver.request(path, &json!({"game":game}), now).is_err());
        }
        let id = init(&mut receiver, now);
        for _ in 1..MAX_SESSIONS {
            init(&mut receiver, now);
        }
        assert!(
            receiver
                .request(path, &json!({"game":"extra"}), now)
                .is_err()
        );
        let later = now + Duration::from_secs(4);
        assert!(matches!(
            send(&mut receiver, later, "heartbeat", json!({"session":id})),
            Payload::Heartbeat
        ));
        init(&mut receiver, now + TIMEOUT);
        assert_eq!(receiver.sessions.len(), 2);
        assert!(matches!(
            send(&mut receiver, now + TIMEOUT, "stop", json!({"session":id})),
            Payload::Stop
        ));
        assert!(
            receiver
                .request(
                    "/v1/lightsync/heartbeat",
                    &json!({"session":id}),
                    now + TIMEOUT
                )
                .is_err()
        );
    }
}
