use super::{Frame, Input, Payload, Report, Router, Source, valid_name};
use crate::config::Rgb;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    game: String,
    level: Option<f32>,
    rgb: Option<Rgb>,
}

impl Router {
    /// The public loopback protocol addresses only game RGB. Never grant
    /// capture permissions or accept output paths on this interface.
    pub fn request(&mut self, path: &str, body: Value, now: Instant) -> Result<Value> {
        if path == "/v1/events" {
            let after = body["after"].as_u64().context("missing cursor")?;
            let reset = match body.get("session") {
                Some(id) => id.as_u64().context("invalid session")? != self.session(),
                None => false,
            };
            let after = if reset { 0 } else { after };
            return Ok(json!({
                "session": self.session(),
                "gap": reset || self.gap(after),
                "events": self.events_after(after).collect::<Vec<_>>(),
            }));
        }
        let name = body["game"]
            .as_str()
            .filter(|n| valid_name(n))
            .context("invalid game")?
            .to_owned();
        let mut action = None;
        let payload = match path {
            "/v1/heartbeat" => Payload::Heartbeat,
            "/v1/stop" => Payload::Stop,
            "/v1/update" => {
                let update: Update = serde_json::from_value(body)?;
                ensure!(
                    update.game == name && (update.level.is_some() || update.rgb.is_some()),
                    "empty update"
                );
                Payload::Update {
                    level: update.level,
                    frame: update
                        .rgb
                        .map(|rgb| Frame::new(1, 1, vec![rgb]))
                        .transpose()?,
                }
            }
            "/v1/event" => {
                let mut fields = body;
                fields
                    .as_object_mut()
                    .context("expected object")?
                    .remove("game");
                action = Some(serde_json::from_value::<Report>(fields)?.normalized()?);
                Payload::Update {
                    level: None,
                    frame: None,
                }
            }
            _ => bail!("unknown endpoint"),
        };
        let source = Source::Ngine;
        self.ingest(
            Input {
                game: name.clone(),
                source,
                stream: 0,
                payload,
            },
            now,
            Duration::from_secs(15),
        )?;
        if let Some(action) = action {
            let ids = self.reports(&name, source, vec![action], now)?;
            ensure!(ids[0] != 0, "another source owns this action");
            Ok(json!({"session":self.session(),"event_id":ids[0]}))
        } else {
            Ok(json!({}))
        }
    }
}
