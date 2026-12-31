//! Per-grant state digests, disposable inbound files and read-only previews.
use super::{
    Access, Lease, digest,
    model::Item,
    requests::{Reply, uuid},
};
use base64::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

pub fn encode(bytes: &[u8]) -> String {
    BASE64_STANDARD.encode(bytes)
}

#[derive(Default)]
pub(super) struct History {
    revision: u64,
    hashes: HashMap<String, [u8; 32]>,
}

impl History {
    // Only fixed-size digests survive the request. Full and delta responses
    // are both computed from a fresh permission-filtered snapshot.
    pub fn packet(&mut self, base: Option<u64>, revision: u64, items: Vec<Item>) -> Value {
        let delta = base == Some(self.revision) && self.revision != 0 && revision > self.revision;
        let mut next = HashMap::with_capacity(items.len());
        let mut changed = Vec::new();
        let mut order = Vec::new();
        for item in items {
            let hash = digest(&serde_json::to_vec(&item).expect("serializable item"));
            if delta {
                order.push(item.id.clone());
            }
            let emit = !delta || self.hashes.get(&item.id) != Some(&hash);
            next.insert(item.id.clone(), hash);
            if emit {
                changed.push(item);
            }
        }
        let mut packet = json!({"protocol":1,"hub":"NGineHub","features":["delta","render","upload"],"items":changed,"revision":revision});
        if delta {
            packet["base"] = self.revision.into();
            packet["order"] = order.into();
        }
        if revision > self.revision {
            self.revision = revision;
            self.hashes = next;
        }
        packet
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chunk {
    id: String,
    offset: usize,
    ext: String,
    data: String,
    last: bool,
}

const LIMIT: usize = 64 * 1024 * 1024;
const PART: usize = 384 * 1024;
const EXPIRE: Duration = Duration::from_secs(120);

pub(super) struct Upload {
    id: String,
    ext: String,
    file: tempfile::NamedTempFile,
    offset: usize,
    ready: bool,
    touched: Instant,
}
impl Upload {
    pub fn path(&self) -> (&Path, &str) {
        (self.file.path(), &self.ext)
    }
}
#[derive(Default)]
pub(super) struct Uploads(HashMap<String, Upload>);
impl Uploads {
    pub fn expire(&mut self) {
        self.0.retain(|_, u| u.touched.elapsed() < EXPIRE);
    }
    pub fn clear(&mut self, phone: &str) {
        self.0.remove(phone);
    }
    pub fn take(&mut self, phone: &str, id: &str) -> Option<Upload> {
        self.expire();
        let upload = self.0.get(phone)?;
        if !upload.ready || upload.id != id {
            return None;
        }
        self.0.remove(phone)
    }
    pub fn accept(&mut self, phone: &str, grant: &Access, lease: &Lease, body: &[u8]) -> Reply {
        if !lease.active() || !(grant.control || grant.profiles || grant.hub) {
            return Reply::error(403, "denied");
        }
        let Ok(chunk) = serde_json::from_slice::<Chunk>(body) else {
            return Reply::error(400, "invalid");
        };
        if !uuid(&chunk.id)
            || !matches!(
                chunk.ext.as_str(),
                "json"
                    | "png"
                    | "bmp"
                    | "gif"
                    | "webp"
                    | "jpg"
                    | "jpeg"
                    | "mp4"
                    | "m4v"
                    | "mov"
                    | "webm"
                    | "ngprofile"
                    | "ngineprofile"
                    | "ngprofile1"
                    | "csv"
            )
        {
            return Reply::error(422, "format");
        }
        let Ok(bytes) = BASE64_STANDARD.decode(chunk.data) else {
            return Reply::error(400, "invalid");
        };
        if bytes.is_empty()
            || bytes.len() > PART
            || chunk.offset.saturating_add(bytes.len()) > LIMIT
        {
            return Reply::error(422, "size");
        }
        self.expire();
        if chunk.offset == 0 {
            // One in-flight file per client, four per process. Never accept a
            // client path or use its suggested basename on the desktop.
            if self.0.len() >= 4 && !self.0.contains_key(phone) {
                return Reply::error(429, "busy");
            }
            let Ok(file) = tempfile::Builder::new()
                .prefix("NgineApp-")
                .suffix(&format!(".{}", chunk.ext))
                .tempfile()
            else {
                return Reply::error(503, "storage");
            };
            self.0.insert(
                phone.into(),
                Upload {
                    id: chunk.id.clone(),
                    ext: chunk.ext.clone(),
                    file,
                    offset: 0,
                    ready: false,
                    touched: Instant::now(),
                },
            );
        }
        let Some(u) = self.0.get_mut(phone) else {
            return Reply::error(409, "expired");
        };
        if u.id != chunk.id || u.ext != chunk.ext || u.offset != chunk.offset || u.ready {
            return Reply::error(409, "offset");
        }
        if u.file.write_all(&bytes).is_err() || chunk.last && u.file.flush().is_err() {
            self.clear(phone);
            return Reply::error(503, "storage");
        }
        u.offset += bytes.len();
        u.ready = chunk.last;
        u.touched = Instant::now();
        Reply::json(200, json!({"offset":u.offset}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delta_tracks_reordering_removals_and_fields_even_if_card_version_is_unchanged() {
        let mut h = History::default();
        let a = Item::new("a", "device", "first", "");
        let mut b = Item::new("b", "device", "second", "");
        let s = h.packet(None, 7, vec![a.clone(), b.clone()]);
        assert!(s.get("base").is_none());
        let s = h.packet(Some(7), 9, vec![b.clone(), a]);
        assert_eq!(s["items"], json!([]));
        assert_eq!(s["order"], json!(["b", "a"]));
        b.read("battery", "Battery", 0);
        let s = h.packet(Some(9), 10, vec![b.clone()]);
        assert_eq!(s["order"], json!(["b"]));
        assert_eq!(s["items"][0]["fields"][0]["value"], 0);
        let s = h.packet(Some(7), 11, vec![b]);
        assert!(s.get("base").is_none() && s["items"].as_array().unwrap().len() == 1);
    }
}
