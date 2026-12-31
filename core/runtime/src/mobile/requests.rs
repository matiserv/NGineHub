//! The server accepts only typed mobile requests. Nothing here resolves a
//! file path or invokes a driver. The Hub is the final authority on changes.
use super::{Access, Lease, Phone, REQUEST_TIMEOUT, Service, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    sync::{Arc, Weak, mpsc},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub id: String,
    pub target: String,
    pub version: String,
    pub changes: Map<String, Value>,
    pub action: String,
}

pub(super) fn uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit() && !b.is_ascii_uppercase(),
        })
}

impl Action {
    pub(super) fn valid(&self) -> bool {
        uuid(&self.id)
            && !self.target.is_empty()
            && self.target.len() <= 256
            && self.action.len() <= 128
            && self.version.len() <= 256
            && self.changes.len() <= 1024
            && [&self.action, &self.target, &self.version]
                .into_iter()
                .all(|s| !s.chars().any(char::is_control))
    }
}

#[derive(Clone, Debug)]
pub enum Call {
    State,
    Delta(u64),
    Render(Action),
    Action(Action),
    Media(String),
}

pub struct Request {
    pub phone_id: String,
    pub access: Access,
    pub call: Call,
    grant: Weak<std::sync::Mutex<Instant>>,
    lease: Weak<Lease>,
    deadline: Instant,
    upload: Option<super::transfer::Upload>,
    history: Option<Arc<std::sync::Mutex<super::transfer::History>>>,
    base: Option<u64>,
    response: mpsc::SyncSender<Reply>,
}

impl Request {
    /// Check again immediately before touching a device or applying a patch.
    pub fn active(&self) -> bool {
        Instant::now() < self.deadline && self.lease.upgrade().is_some_and(|l| l.active())
    }
    /// Diagnostics can outlive a single HTTP request but never the grant.
    pub fn session_active(&self) -> impl Fn() -> bool + Send + use<> {
        let grant = self.grant.clone();
        move || grant.upgrade().is_some()
    }
    /// Each request has its own TLS connection. Only an authenticated request
    /// from this same phone refreshes the foreground preview heartbeat.
    pub fn preview_active(&self) -> impl Fn() -> bool + Send + use<> {
        let grant = self.grant.clone();
        move || {
            grant.upgrade().is_some_and(|last| {
                last.lock()
                    .is_ok_and(|at| at.elapsed() < Duration::from_secs(5))
            })
        }
    }
    pub fn upload(&self) -> Option<(&std::path::Path, &str)> {
        self.upload.as_ref().map(|u| u.path())
    }
    pub fn snapshot(self, revision: u64, items: Vec<super::model::Item>) {
        let Some(history) = &self.history else { return };
        if !self.active() {
            return;
        }
        let packet = history.lock().unwrap().packet(self.base, revision, items);
        self.respond(200, packet);
    }
    pub fn respond(self, status: u16, json: Value) {
        if self.active() {
            let _ = self.response.try_send(Reply::json(status, json));
        }
    }
    pub fn media(self, file: File) {
        if self.active() && matches!(self.call, Call::Media(_)) && self.access.clips {
            let _ = self.response.try_send(Reply::Media(file));
        }
    }
}

#[derive(Clone)]
pub(super) struct Json {
    pub status: u16,
    pub bytes: Arc<[u8]>,
}

pub(super) enum Reply {
    Json(Json),
    Media(File),
}

impl Reply {
    pub fn json(status: u16, value: Value) -> Self {
        Self::Json(Json {
            status,
            bytes: serde_json::to_vec(&value).unwrap().into(),
        })
    }
    pub fn error(status: u16, code: &'static str) -> Self {
        Self::json(status, json!({"error":code}))
    }
}

struct Receipt {
    id: String,
    hash: [u8; 32],
    created: Instant,
    reply: Option<Json>,
}

#[derive(Default)]
pub(super) struct Receipts(HashMap<String, VecDeque<Receipt>>);

const RECEIPT_TTL: Duration = Duration::from_secs(900);
const MAX_RECEIPTS: usize = 256;

impl Receipts {
    /// Keep a tombstone so reducing a grant can neither replay an action nor
    /// disclose its old response to the new, potentially narrower scope.
    pub fn forget(&mut self, phone_id: &str) {
        if let Some(history) = self.0.get_mut(phone_id) {
            for receipt in history {
                receipt.reply = Some(Json {
                    status: 404,
                    bytes: Arc::from(br#"{"error":"unknown"}"#.as_slice()),
                });
            }
        }
    }
    pub fn revoke(&mut self, phone_id: &str) {
        self.0.remove(phone_id);
    }
    fn history(&mut self, phone_id: &str) -> &mut VecDeque<Receipt> {
        let history = self.0.entry(phone_id.to_owned()).or_default();
        while history
            .front()
            .is_some_and(|r| r.created.elapsed() >= RECEIPT_TTL)
        {
            history.pop_front();
        }
        history
    }
    pub fn result(&mut self, phone_id: &str, id: &str) -> Reply {
        match self.history(phone_id).iter().find(|r| r.id == id) {
            Some(Receipt { reply: Some(v), .. }) => Reply::Json(v.clone()),
            Some(r) if r.created.elapsed() < REQUEST_TIMEOUT => {
                Reply::json(202, json!({"status":"pending"}))
            }
            _ => Reply::error(404, "unknown"),
        }
    }
    fn begin(&mut self, phone_id: &str, action: &Action) -> Option<Reply> {
        let history = self.history(phone_id);
        let hash = digest(&serde_json::to_vec(action).unwrap());
        if let Some(r) = history.iter().find(|r| r.id == action.id) {
            return Some(if hash == r.hash {
                self.result(phone_id, &action.id)
            } else {
                Reply::error(409, "id_reused")
            });
        }
        if history.len() >= MAX_RECEIPTS {
            if let Some(idx) = history
                .iter()
                .position(|r| r.reply.is_some() || r.created.elapsed() >= REQUEST_TIMEOUT)
            {
                history.remove(idx);
            } else {
                return Some(Reply::error(429, "busy"));
            }
        }
        history.push_back(Receipt {
            id: action.id.clone(),
            hash,
            created: Instant::now(),
            reply: None,
        });
        None
    }
    fn finish(&mut self, phone_id: &str, id: &str, reply: &Reply) {
        // Keep only small acknowledgements. Unusually large results are
        // unconfirmed if lost, never an instruction to re-issue a command.
        if let Reply::Json(v) = reply
            && v.bytes.len() <= 8192
            && let Some(r) = self.history(phone_id).iter_mut().find(|r| r.id == id)
        {
            r.reply = Some(v.clone());
        }
    }
}

impl Service {
    pub(super) fn dispatch(&self, lease: &Arc<Lease>, phone: Phone, call: Call) -> Reply {
        let id = if let Call::Action(action) = &call {
            let mut session = self.lock();
            if !lease.active() {
                return Reply::error(401, "revoked");
            }
            if let Some(response) = session.receipts.begin(&phone.id, action) {
                return response;
            }
            Some(action.id.clone())
        } else {
            None
        };
        let mut call = call;
        let mut upload = None;
        let mut base = None;
        if let Call::Action(a) = &mut call
            && let Some(file) = a.changes.remove("__file")
        {
            upload = file
                .as_str()
                .and_then(|id| self.lock().uploads.take(&phone.id, id));
            if upload.is_none() {
                let reply = Reply::error(409, "expired");
                self.lock().receipts.finish(&phone.id, &a.id, &reply);
                return reply;
            }
        }
        if let Call::Delta(r) = call {
            base = Some(r);
            call = Call::State;
        }
        let history = if matches!(call, Call::State) {
            let mut session = self.lock();
            if !lease.active() {
                return Reply::error(401, "revoked");
            }
            Some(session.history.entry(phone.id.clone()).or_default().clone())
        } else {
            None
        };
        let (tx, rx) = mpsc::sync_channel(1);
        let deadline = Instant::now() + REQUEST_TIMEOUT;
        let request = Request {
            phone_id: phone.id.clone(),
            access: phone.access,
            call,
            grant: {
                let mut session = self.lock();
                if !lease.active() || !self.running.load(std::sync::atomic::Ordering::Acquire) {
                    return Reply::error(401, "revoked");
                }
                let pulse = session
                    .grants
                    .entry(phone.id.clone())
                    .or_insert_with(|| Arc::new(std::sync::Mutex::new(Instant::now())));
                *pulse.lock().unwrap() = Instant::now();
                Arc::downgrade(pulse)
            },
            lease: Arc::downgrade(lease),
            deadline,
            upload,
            history,
            base,
            response: tx,
        };
        let reply = if self.tx.try_send(request).is_err() {
            Reply::error(503, "busy")
        } else {
            loop {
                if !lease.active() {
                    return Reply::error(401, "revoked");
                }
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(result) => break result,
                    Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => continue,
                    Err(_) => break Reply::error(504, "unknown"),
                }
            }
        };
        if let Some(id) = id {
            let mut session = self.lock();
            if lease.active() {
                session.receipts.finish(&phone.id, &id, &reply);
            }
        }
        reply
    }
}
