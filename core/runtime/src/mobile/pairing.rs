//! Single-use invitation, phone comparison and persistent per-phone grants.
//! Only the authenticated holder of a pending ticket can collect a token.
use super::{Server, digest, hex, identity, invalid, requests::Reply};
use qrcodegen::{QrCode, QrCodeEcc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const LIFETIME: Duration = Duration::from_secs(180);
const MAX_PHONES: usize = 32;
const MAX_ATTEMPTS: u8 = 8;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Access {
    pub control: bool,
    pub profiles: bool,
    pub hardware: bool,
    pub hub: bool,
    pub clips: bool,
    pub reports: bool,
    /// Empty allows all device IDs. Nothing grants access to the local SDK.
    pub devices: Vec<String>,
}

impl Access {
    pub fn full() -> Self {
        Self {
            control: true,
            profiles: true,
            hardware: true,
            hub: true,
            clips: true,
            reports: true,
            devices: Vec::new(),
        }
    }
    pub fn permits(&self, id: &str) -> bool {
        self.devices.is_empty() || self.devices.iter().any(|key| key == id)
    }
    fn valid(&self) -> bool {
        self.devices.len() <= 128
            && self
                .devices
                .iter()
                .all(|id| !id.is_empty() && id.len() <= 2048 && !id.chars().any(char::is_control))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Phone {
    pub id: String,
    pub name: String,
    pub access: Access,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    phone: Phone,
    hash: [u8; 32],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    fingerprint: String,
    grants: Vec<Grant>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Invite {
    pub manual: String,
    pub qr: String,
    pub expires: Instant,
}

/// One pixel per module, including a white 4-module border on all sides.
/// Scale with nearest-neighbour sampling at a whole-number factor.
pub fn qr(data: &str) -> Option<image::GrayImage> {
    let code = QrCode::encode_text(data, QrCodeEcc::Medium).ok()?;
    let width = code.size() as u32 + 8;
    Some(image::GrayImage::from_fn(width, width, |x, y| {
        image::Luma([if code.get_module(x as i32 - 4, y as i32 - 4) {
            0
        } else {
            255
        }])
    }))
}

#[derive(Clone, PartialEq, Eq)]
pub struct Pending {
    pub ticket: String,
    pub name: String,
    pub code: String,
    pub expires: Instant,
}

enum Pair {
    Open {
        invite: Invite,
        secret: String,
        attempts: u8,
    },
    Waiting(Pending),
    Granted {
        ticket: String,
        phone_id: String,
        token: Zeroizing<String>,
        expires: Instant,
    },
}

pub(super) struct Registry {
    path: PathBuf,
    book: Book,
    pair: Option<Pair>,
}

fn valid_name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.chars().count() <= 48
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn random<const N: usize>() -> io::Result<String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| io::ErrorKind::Other)?;
    Ok(hex(&bytes))
}

fn number(range: u64) -> io::Result<u64> {
    getrandom::u64()
        .map(|n| n % range)
        .map_err(|_| io::ErrorKind::Other.into())
}

fn same(a: &str, b: &str) -> bool {
    bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

impl Registry {
    pub fn open(dir: &Path, fingerprint: &str) -> io::Result<Self> {
        let path = dir.join("phones.dpapi");
        let book = if let Some(sealed) = identity::load(&path)? {
            let clear = Zeroizing::new(crate::dpapi::unprotect(&sealed)?);
            let book: Book = serde_json::from_slice(&clear)?;
            if book.fingerprint != fingerprint
                || book.grants.len() > MAX_PHONES
                || book.grants.iter().enumerate().any(|(i, g)| {
                    g.phone.id.len() != 32
                        || !g.phone.access.valid()
                        || !valid_name(&g.phone.name)
                        || book.grants[..i]
                            .iter()
                            .any(|old| g.hash == old.hash || g.phone.id == old.phone.id)
                })
            {
                return Err(invalid());
            }
            book
        } else {
            Book {
                fingerprint: fingerprint.to_owned(),
                grants: Vec::new(),
            }
        };
        Ok(Self {
            book,
            path,
            pair: None,
        })
    }
    fn save(&mut self, grants: Vec<Grant>) -> io::Result<()> {
        let book = Book {
            fingerprint: self.book.fingerprint.clone(),
            grants,
        };
        let clear = Zeroizing::new(serde_json::to_vec(&book)?);
        if clear.len() > 1024 * 1024 {
            return Err(invalid());
        }
        identity::store(&self.path, &crate::dpapi::protect(&clear)?)?;
        self.book = book;
        Ok(())
    }
    pub fn auth(&self, token: &str) -> Option<Phone> {
        if token.len() != 64 {
            return None;
        }
        let hash = digest(token.as_bytes());
        self.book
            .grants
            .iter()
            .find(|g| bool::from(g.hash.ct_eq(&hash)))
            .map(|g| g.phone.clone())
    }
    pub fn cancel(&mut self) {
        self.pair = None
    }
    fn current(&mut self) -> Option<&mut Pair> {
        let expires = match self.pair.as_ref()? {
            Pair::Open { invite, .. } => invite.expires,
            Pair::Waiting(p) => p.expires,
            Pair::Granted { expires, .. } => *expires,
        };
        if Instant::now() >= expires {
            self.cancel()
        }
        self.pair.as_mut()
    }

    pub fn begin(&mut self, invite: &str, name: &str) -> Reply {
        if !valid_name(name) {
            return Reply::error(400, "name");
        }
        let Some(Pair::Open {
            invite: open,
            attempts,
            secret,
        }) = self.current()
        else {
            return denied();
        };
        if !same(invite, secret) && !same(invite, &open.manual) {
            *attempts += 1;
            if *attempts >= MAX_ATTEMPTS {
                self.cancel()
            }
            return denied();
        }
        let (Ok(ticket), Ok(code)) = (random::<32>(), number(1_000_000)) else {
            return Reply::error(500, "random");
        };
        let pending = Pending {
            ticket,
            name: name.trim().to_owned(),
            code: format!("{code:06}"),
            expires: open.expires,
        };
        let result = Reply::json(
            200,
            json!({"ticket":pending.ticket,"code":pending.code,"expires":pending.expires.saturating_duration_since(Instant::now()).as_secs()}),
        );
        self.pair = Some(Pair::Waiting(pending));
        result
    }

    pub fn claim(&mut self, poll: &str) -> Reply {
        match self.current() {
            Some(Pair::Waiting(p)) if same(poll, &p.ticket) => {
                return Reply::json(202, json!({"status":"pending"}));
            }
            Some(Pair::Granted { ticket, .. }) if same(poll, ticket) => {}
            _ => return denied(),
        }
        let Some(Pair::Granted {
            phone_id, token, ..
        }) = self.pair.take()
        else {
            return denied();
        };
        let Some(phone) = self.book.grants.iter().find(|g| g.phone.id == phone_id) else {
            return denied();
        };
        Reply::json(
            200,
            json!({"id":phone_id,"access":phone.phone.access,"token":token.as_str()}),
        )
    }

    fn approve(&mut self, ticket: &str, access: Access) -> io::Result<Phone> {
        let Some(Pair::Waiting(p)) = self.current() else {
            return Err(invalid());
        };
        if !same(ticket, &p.ticket) || !access.valid() {
            return Err(invalid());
        }
        let expires = p.expires;
        let phone = Phone {
            id: random::<16>()?,
            name: p.name.clone(),
            access,
        };
        let token = Zeroizing::new(random::<32>()?);
        let mut next = self.book.grants.clone();
        if next.len() >= MAX_PHONES {
            return Err(invalid());
        }
        next.push(Grant {
            hash: digest(token.as_bytes()),
            phone: phone.clone(),
        });
        self.save(next)?;
        self.pair = Some(Pair::Granted {
            ticket: ticket.to_owned(),
            phone_id: phone.id.clone(),
            token,
            expires,
        });
        Ok(phone)
    }
}

fn denied() -> Reply {
    Reply::error(403, "invitation")
}

impl Server {
    pub fn phones(&self) -> Vec<Phone> {
        self.service
            .lock()
            .pairing
            .book
            .grants
            .iter()
            .map(|g| g.phone.clone())
            .collect()
    }
    pub fn invite(&self) -> io::Result<Invite> {
        let mut state = self.service.lock();
        if state.pairing.book.grants.len() >= MAX_PHONES {
            return Err(invalid());
        }
        let secret = random::<16>()?;
        let invite = Invite {
            manual: format!("{:08}", number(100_000_000)?),
            qr: json!({
                "v":1,
                "address":self.address.to_string(),
                "fingerprint":self.fingerprint,
                "invite":secret
            })
            .to_string(),
            expires: Instant::now() + LIFETIME,
        };
        state.pairing.pair = Some(Pair::Open {
            invite: invite.clone(),
            secret,
            attempts: 0,
        });
        Ok(invite)
    }
    pub fn invitation(&self) -> Option<Invite> {
        match self.service.lock().pairing.current() {
            Some(Pair::Open { invite, .. }) => Some(invite.clone()),
            _ => None,
        }
    }
    pub fn pending(&self) -> Option<Pending> {
        match self.service.lock().pairing.current() {
            Some(Pair::Waiting(p)) => Some(p.clone()),
            _ => None,
        }
    }
    pub fn cancel(&self) {
        self.service.lock().pairing.cancel()
    }
    pub fn confirm(&self, ticket: &str, access: Access) -> io::Result<Phone> {
        self.service.lock().pairing.approve(ticket, access)
    }
    pub fn set_access(&self, id: &str, access: Access) -> io::Result<()> {
        if !access.valid() {
            return Err(invalid());
        }
        let mut state = self.service.lock();
        let mut grants = state.pairing.book.grants.clone();
        grants
            .iter_mut()
            .find(|g| g.phone.id == id)
            .ok_or_else(invalid)?
            .phone
            .access = access;
        state.pairing.save(grants)?;
        state.invalidate(id);
        Ok(())
    }
    pub fn revoke(&self, id: &str) -> io::Result<()> {
        let mut state = self.service.lock();
        let mut grants = state.pairing.book.grants.clone();
        let index = grants
            .iter()
            .position(|g| g.phone.id == id)
            .ok_or_else(invalid)?;
        grants.remove(index);
        state.pairing.save(grants)?;
        if matches!(state.pairing.pair.as_ref(),Some(Pair::Granted{phone_id,..}) if phone_id==id) {
            state.pairing.cancel()
        }
        state.invalidate(id);
        state.receipts.revoke(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_invitation_cannot_start_pairing_by_code_or_qr() {
        let dir = tempfile::tempdir().unwrap();
        let mut registry = Registry::open(dir.path(), "test").unwrap();
        for code in ["12345678", "qr-secret"] {
            registry.pair = Some(Pair::Open {
                invite: Invite {
                    manual: "12345678".into(),
                    qr: String::new(),
                    expires: Instant::now(),
                },
                secret: "qr-secret".into(),
                attempts: 0,
            });
            assert!(matches!(registry.begin(code, "Android"), Reply::Json(v) if v.status == 403));
            assert!(registry.pair.is_none());
            assert!(registry.book.grants.is_empty());
        }
    }

    #[test]
    fn timeout_also_applies_to_the_pc_confirmation_step() {
        let dir = tempfile::tempdir().unwrap();
        let mut registry = Registry::open(dir.path(), "test").unwrap();
        registry.pair = Some(Pair::Waiting(Pending {
            ticket: "ticket".into(),
            name: "phone".into(),
            code: "000000".into(),
            expires: Instant::now(),
        }));
        assert!(registry.approve("ticket", Access::full()).is_err());
        assert!(registry.pair.is_none());
        assert!(registry.book.grants.is_empty());
        assert!(!registry.path.exists());
    }
}
