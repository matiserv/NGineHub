//! Standalone acceptance runner for a disposable Android emulator. Nothing
//! mounts the desktop UI, starts device integrations or talks to real engines.
use super::*;
use ngine_core::{
    audio_tools::{Channels, ChatMixSource},
    desk::SyncMode,
    lights::{self, Look},
    screen::{Display, Kind, Layout, Widget},
};
use std::{
    fs,
    net::Ipv4Addr,
    path::PathBuf,
    time::{Duration, Instant},
};

const DISPLAY: Display = Display {
    width: 128,
    height: 32,
    round: false,
    mono: true,
};
const NAME: &str = "Rival 5  #1";

#[derive(serde::Serialize, serde::Deserialize)]
struct Lab {
    deck: Deck,
    channels: Channels,
    screen: Layout,
    live: SyncProfile,
}

fn sample_scene() -> ngine_core::scenes::Scene {
    ngine_core::scenes::Scene {
        id: 1,
        name: "Evening".into(),
        profile: SyncProfile {
            mode: SyncMode::Rainbow,
            brightness: 0.37,
            ..Default::default()
        },
    }
}

impl Lab {
    fn screen(&self) -> Item {
        system::screen_card(
            "fixture",
            "OLED",
            DISPLAY,
            Some(&self.screen),
            &Access::full(),
        )
    }
    fn scene(&self, g: &Access) -> Item {
        lighting::scene_card(&sample_scene(), g, self.live, self.live, None, None)
    }
    fn cards(&mut self, devices: &[lighting::Local], g: &Access) -> Vec<Item> {
        let mut cards = vec![self.scene(g)];
        if g != &Access::full() {
            return cards;
        }
        cards.push(self.screen());
        cards.push(profiles::assignments("fixture1", NAME, &self.deck, true));
        for local in devices {
            local.add(&Access::full(), &mut cards);
        }
        for i in 0..=self.deck.profiles.len() {
            cards.push(profiles::profile("fixture1", NAME, &self.deck, i));
        }
        let current = &self.deck.profiles[self.deck.selected];
        for m in current.macros.iter().map(Some).chain([None]) {
            cards.push(profiles::macro_item("fixture1", NAME, &self.deck, true, m));
        }
        cards.extend(audio::fixture_cards(&mut self.channels));
        cards
    }
    fn run(&mut self, req: &Request, a: &Action, devices: &[lighting::Local]) -> Outcome {
        if a.target == "scene-1" && a.action == "activate" && matches!(req.call, Call::Action(_)) {
            self.scene(&req.access).check(a)?;
            access(req)?;
            self.live = lighting::scene_target(&sample_scene(), self.live);
            return saved();
        }
        if req.access != Access::full() {
            return Err(Failure::Denied);
        }
        if let Some(local) = devices.iter().find(|l| l.id == a.target)
            && (a.action == "apply" || matches!(req.call, Call::Render(_)))
        {
            if a.changes.contains_key("favorites") {
                return Err(Failure::Denied);
            }
            return local.run(req, a);
        }
        if a.target.starts_with("audio-") {
            if matches!(&req.call, Call::Render(_)) != (a.action == "eq") {
                return Err(Failure::Denied);
            }
            return audio::fixture_edit(&mut self.channels, a);
        }
        if !matches!(req.call, Call::Action(_)) {
            return Err(Failure::Denied);
        }
        if a.action == "create" || (a.action == "apply" && a.target == "profile-fixture1-bindings")
        {
            let mut deck = self.deck.clone();
            profiles::patch(&mut deck, "fixture1", NAME, true, a)?;
            self.deck = deck;
        } else if a.action == "apply" {
            self.screen().check(a)?;
            self.screen = system::edited(self.screen.clone(), DISPLAY, a)?;
        } else {
            return Err(Failure::Invalid);
        }
        saved()
    }
}

#[test]
#[ignore = "Windows only: launch in its own process with fresh NGINEAPP_INTEROP_DIR = LOCALAPPDATA"]
fn android_workspace() {
    // Refuse the normal profile, including when somebody invokes all ignored tests.
    let dir = PathBuf::from(std::env::var_os("NGINEAPP_INTEROP_DIR").unwrap());
    assert!(
        dir.is_absolute()
            && dir
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("03-workspace-")
    );
    assert_eq!(ngine_platform::data_dir().unwrap(), dir.join("NGineHub"));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    let path = dir.join("saved.json");
    let devices = [lighting::Local::fixture(1), lighting::Local::fixture(2)];
    let mut look = Look::default();
    look.lighting.set_profile(SyncProfile {
        mode: SyncMode::Rainbow,
        brightness: 1.,
        ..Default::default()
    });
    for local in &devices {
        lights::save(&local.key, &look).unwrap()
    }
    let mut lab = Lab {
        deck: Deck::default(),
        live: SyncProfile::default(),
        channels: Channels {
            mix_source: ChatMixSource::Slider,
            ..Default::default()
        },
        screen: Layout {
            widgets: vec![Widget::new(Kind::Text)],
            ..Default::default()
        },
    };
    let start = Instant::now();
    for round in 0..2 {
        let (sender, rx) = async_channel::bounded(8);
        let server = Server::start(Ipv4Addr::LOCALHOST, sender).unwrap();
        let mut revision = 0;
        // Hold one receipt until the Android client has closed the original
        // socket and fetched fresh state. The saved mix must not be replayed.
        let mut held: Option<Request> = None;
        let mut mix_writes = 0;
        if round == 0 {
            fs::write(dir.join("qr.json"), server.invite().unwrap().qr).unwrap();
        } else {
            lab = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(server.phones().len(), 1);
            assert_eq!(lab.deck.profiles[lab.deck.selected].bindings.len(), 1);
            assert_eq!(lab.channels.balance, -37);
            assert_eq!(lab.screen.widgets[0].text, "NgineApp");
            assert!(
                lights::load(&devices[0].key)
                    .unwrap()
                    .zones
                    .contains_key(&0)
            );
            assert_eq!(lights::load(&devices[1].key).unwrap(), look);
            fs::write(dir.join("reader.json"), server.invite().unwrap().qr).unwrap();
            fs::write(dir.join("ready.txt"), "ready").unwrap();
        }
        while !dir
            .join(if round == 0 {
                "restart.txt"
            } else {
                "done.txt"
            })
            .exists()
        {
            assert!(start.elapsed() < Duration::from_secs(420), "timeout");
            if let Some(p) = server.pending() {
                let grant = if round == 0 {
                    Access::full()
                } else {
                    Access::default()
                };
                server.confirm(&p.ticket, grant).unwrap();
            }
            if round == 1
                && dir.join("revoke.txt").exists()
                && let Some(phone) = server.phones().into_iter().find(|p| p.access.control)
            {
                server.revoke(&phone.id).unwrap();
                fs::write(dir.join("revoked.txt"), "revoked").unwrap();
            }
            if let Ok(req) = rx.try_recv() {
                match &req.call {
                    Call::State => {
                        if let Some(write) = held.take() {
                            write.respond(200, json!({"status":"saved"}));
                        }
                        revision += 1;
                        let cards = lab.cards(&devices, &req.access);
                        req.snapshot(revision, cards);
                    }
                    Call::Render(a) | Call::Action(a) => {
                        let outcome = lab.run(&req, a, &devices);
                        eprintln!("{} {} {:?}", a.target, a.action, outcome.as_ref().err());
                        match outcome {
                            Ok(Response::Json(data)) => req.respond(200, data),
                            Ok(_) => {
                                fs::write(&path, serde_json::to_vec(&lab).unwrap()).unwrap();
                                if a.target == "audio-chatmix" {
                                    mix_writes += 1;
                                    assert_eq!(mix_writes, 1);
                                    held = Some(req);
                                } else {
                                    req.respond(200, json!({"status":"saved"}));
                                }
                            }
                            Err(Failure::Denied) => req.respond(403, json!({"error":"denied"})),
                            Err(Failure::Conflict) => req.respond(409, json!({"error":"conflict"})),
                            Err(_) => req.respond(400, json!({"error":"invalid"})),
                        }
                    }
                    _ => req.respond(403, json!({"error":"denied"})),
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(held.is_none());
        assert_eq!(mix_writes, usize::from(round == 0));
        if round == 1 {
            assert_eq!(lab.live, lighting::scene_target(&sample_scene(), lab.live));
            let phones = server.phones();
            assert_eq!(phones.len(), 1);
            assert_eq!(phones[0].access, Access::default());
        }
    }
}
