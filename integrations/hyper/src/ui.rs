//! Okno panelu.

use gpui::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div,
    prelude::*, px,
};

use crate::audio::Side;
use crate::devices::{Charge, Kind, Model, Noise, Polar};
use crate::hid::Target;
use crate::hub::{Device, Hub};
use crate::lighting::{Lighting, Mode, Zones};
use crate::protocol::{AUTO_OFF, Dpi, Motion, Protocol};
use crate::widgets::*;
use ngine_core::config::{Rgb, Tint};
use ngine_ui::{
    DeviceKind,
    widgets::{background_field, color_field, device_page, hex, labeled, select},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slider {
    Gain,
    Volume,
    Brightness,
    Zone(usize),
    Speed,
    Dpi,
}

pub struct Panel {
    hub: Entity<Hub>,
    /// Brak filtra oznacza pełny panel z własną nawigacją.
    filter: Option<DeviceKind>,
    instance: Option<String>,
    displayed: Option<Target>,
    program: bool,
    controls: Controls<Self>,
}

/// Jeden cykl widoczny od razu, bez dodatkowej pętli animacji okna.
fn local_preview(lighting: Lighting, color: bool, zones: Zones, single: bool) -> gpui::Div {
    let samples = (0..=24).map(|step| {
        let progress = step as f32 / 24.;
        let cycles = if (zones.enabled && zones.tint == Tint::Original)
            || (lighting.mode == Mode::Breathe && zones.tint == Tint::Dual)
        {
            progress * 2.
        } else {
            progress
        };
        let local = zones.apply(lighting, if single { 0.5 } else { progress }, cycles);
        let sample = local.preview(cycles.fract(), color);
        div()
            .flex_1()
            .h(px(14.))
            .rounded_sm()
            .bg(gpui::rgb(hex(sample)))
    });
    labeled(
        ngine_core::t!("hyper.local_preview"),
        row().gap(px(2.)).children(samples),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Card {
    /// Dźwięk mikrofonu albo słuchawek.
    Sound,
    Polar,
    Noise,
    AutoOff,
    Motion,
    Lights,
}

/// Ramki w lewej i prawej kolumnie. Pokazujemy tylko to, co urządzenie umie.
fn cards(device: &Device) -> [Vec<Card>; 2] {
    let model = device.model;
    let lights = model.lights.is_some().then_some(Card::Lights);
    let mut left: Vec<Card> = [
        (model.has_microphone(), Card::Sound),
        (!model.polars.is_empty(), Card::Polar),
        (model.protocol.noise(), Card::Noise),
        (model.protocol.auto_off(model), Card::AutoOff),
        (model.max_dpi.is_some(), Card::Motion),
    ]
    .into_iter()
    .filter_map(|(present, card)| present.then_some(card))
    .collect();
    let mut right = vec![];
    if left.is_empty() {
        left.extend(lights);
    } else {
        right.extend(lights);
    }
    [left, right]
}

/// Mikrofon może nie mieć wyjścia na słuchawki.
fn second_slider(device: &Device) -> bool {
    device.model.kind == Kind::Headset || device.volume.is_some()
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Device(usize),
    Program,
}

impl std::ops::Deref for Panel {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}

impl std::ops::DerefMut for Panel {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

/// Hub pamięta ostatnie urządzenie także po odłączeniu. W widoku kategorii
/// pokazujemy wyłącznie obecne modele, także te podłączone przez odbiornik.
fn visible(model: &Model, connected: bool, kind: DeviceKind) -> bool {
    connected && DeviceKind::from(model.kind) == kind
}

fn models_in(hub: &Hub, kind: DeviceKind) -> impl Iterator<Item = (usize, &Target)> + '_ {
    hub.devices
        .iter()
        .enumerate()
        .filter(move |(_, d)| visible(d.model, d.connected, kind) && d.target.alive())
        .map(|(index, device)| (index, &device.target))
}

fn matches_instance(target: &Target, instance: Option<&str>) -> bool {
    instance.is_none_or(|id| id == &*target.instance)
}

fn focus_device(hub: &Entity<Hub>, kind: DeviceKind, instance: Option<&str>, cx: &mut App) {
    let current = hub.read(cx).shown();
    if visible(current.model, current.connected, kind)
        && matches_instance(&current.target, instance)
    {
        return;
    }
    let first = models_in(hub.read(cx), kind)
        .find(|(_, target)| matches_instance(target, instance))
        .map(|(index, _)| index);
    if let Some(index) = first {
        // Wyświetlenie kategorii nie jest zmianą ustawień użytkownika.
        hub.update(cx, |hub, _| hub.selected = index);
    }
}

pub fn mount(
    hub: Entity<Hub>,
    filter: Option<DeviceKind>,
    instance: Option<String>,
    cx: &mut App,
) -> gpui::AnyView {
    if let Some(kind) = filter {
        focus_device(&hub, kind, instance.as_deref(), cx);
    }
    cx.new(|cx| {
        cx.observe(&hub, move |panel: &mut Panel, hub, cx| {
            if let Some(kind) = filter {
                focus_device(&hub, kind, panel.instance.as_deref(), cx);
            }
            cx.notify();
        })
        .detach();
        Panel {
            hub,
            filter,
            instance,
            displayed: None,
            program: false,
            controls: Controls::new(cx),
        }
    })
    .into()
}

const MIN_DPI: f32 = 200.0;

/// Suwak rozdzielczości rośnie wykładniczo: od 400 do 800 jest tak samo daleko
/// jak od 8000 do 16000.
fn dpi_at(ratio: f32, max: u16, step: f32) -> u16 {
    let dpi = MIN_DPI * (max as f32 / MIN_DPI).powf(ratio);
    ((dpi / step).round() * step) as u16
}

fn dpi_ratio(dpi: u16, max: u16) -> f32 {
    (dpi as f32 / MIN_DPI).ln() / (max as f32 / MIN_DPI).ln()
}

/// Jedno zdanie o tym, co się dzieje z urządzeniem innym niż mikrofon.
fn status(device: &Device) -> String {
    if !device.awake {
        return match device.model.kind {
            Kind::Headset => ngine_core::t!("hyper.range"),
            Kind::Keyboard => ngine_core::t!("hyper.sleep_key"),
            _ => ngine_core::t!("hyper.sleep_mouse"),
        }
        .into();
    }
    let mut text = match (device.battery, device.charge) {
        (_, Charge::Full) => ngine_core::t!("hyper.full").into(),
        (Some(percent), Charge::Charging) => ngine_core::t!("hyper.charging"),
        (Some(percent), Charge::None) => ngine_core::t!("hyper.battery"),
        (None, _) => ngine_core::t!("hyper.connected").into(),
    };
    if device.muted_by_hand() {
        text += ngine_core::t!("hyper.hardware_mute");
    } else if device.model.has_microphone() && device.muted() {
        text += ngine_core::t!("hyper.muted_note");
    }
    text
}

impl Panel {
    fn edit(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Hub, &mut Context<Hub>)) {
        self.hub.update(cx, |hub, cx| {
            // Nie kieruj kliknięcia do innego sprzętu podłączonego pomiędzy
            // narysowaniem kontrolki a odebraniem zdarzenia.
            if !self.program
                && (self.displayed.as_ref() != Some(&hub.shown().target)
                    || (self.filter.is_some()
                        && (!hub.shown().connected || !hub.shown().target.alive())))
            {
                return;
            }
            change(hub, cx);
            cx.notify();
        });
    }

    pub fn slide(&mut self, slider: Slider, value: f32, cx: &mut Cx) {
        self.edit(cx, |hub, cx| match slider {
            Slider::Gain => hub.set_level(Side::Gain, value),
            Slider::Volume => hub.set_level(Side::Volume, value),
            Slider::Brightness => hub.set_lighting(cx, |l| l.brightness = value),
            Slider::Zone(zone) => hub.edit_lights(cx, |settings| {
                settings.zones.levels[zone] = (value.clamp(0., 1.) * 100.).round() as u8;
            }),
            Slider::Speed => hub.set_lighting(cx, |l| l.speed = value),
            Slider::Dpi => {
                let device = hub.shown();
                let step = match device.model.protocol {
                    Protocol::Radio(Dpi::Coarse) => 100.0,
                    _ => 50.0,
                };
                if let (Some(max), Some(motion)) = (device.model.max_dpi, device.settings.motion) {
                    let dpi = dpi_at(value, max, step);
                    hub.set_motion(cx, Some(Motion { dpi, ..motion }));
                }
            }
        });
    }

    fn navigation(&self, cx: &mut Cx) -> ngine_ui::widgets::PanelNavigation {
        let hub = self.hub.read(cx);
        let current = hub.shown().model.name;
        let selected = if self.program {
            Section::Program
        } else {
            Section::Device(
                hub.devices
                    .iter()
                    .position(|d| d.model.name == current)
                    .unwrap_or(hub.selected),
            )
        };
        let mut names = std::collections::HashSet::new();
        let mut tabs = hub
            .devices
            .iter()
            .enumerate()
            .filter(|(_, device)| names.insert(device.model.name))
            .map(|(index, device)| {
                let model = device.model;
                (
                    Section::Device(index),
                    model.name,
                    DeviceKind::from(model.kind).icon(),
                    ngine_core::t!("hyper.devices"),
                )
            })
            .collect::<Vec<_>>();
        tabs.push((
            Section::Program,
            ngine_core::t!("hyper.app"),
            Icon::Gear,
            "",
        ));
        sidebar(&tabs, selected, cx, |panel, section, cx| {
            panel.program = section == Section::Program;
            if let Section::Device(index) = section {
                panel.edit(cx, |hub, cx| hub.select(index, cx));
            }
        })
    }

    fn model_picker(&self, cx: &mut Cx) -> Option<AnyElement> {
        if self.instance.is_some() {
            return None;
        }
        let hub = self.hub.read(cx);
        let kind = DeviceKind::from(hub.shown().model.kind);
        let models = models_in(hub, kind)
            .filter(|(_, target)| {
                self.filter.is_some() || target.model.name == hub.shown().model.name
            })
            .map(|(_, target)| target.clone())
            .collect::<Vec<_>>();
        if models.len() < 2 {
            return None;
        }
        let mut names = Vec::<gpui::SharedString>::new();
        let mut current = None;
        for (index, target) in models.iter().enumerate() {
            let name = target.model.name;
            let same = |other: &&Target| other.model.name == name;
            let label = if models.iter().filter(same).count() > 1 {
                let number = models[..index].iter().filter(same).count() + 1;
                format!("{name} #{number}").into()
            } else {
                gpui::SharedString::from(name)
            };
            if target == &hub.shown().target {
                current = Some(label.clone());
            }
            names.push(label);
        }
        Some(select(
            "hyper-model",
            ngine_core::t!("hyper.model"),
            current?,
            names,
            self,
            cx,
            move |panel, selected, cx| {
                let Some(target) = models.get(selected) else {
                    return;
                };
                panel.edit(cx, |hub, cx| {
                    // Używamy tożsamości połączenia. Po odłączeniu innego
                    // urządzenia pozycje w wektorze mogą się zmienić.
                    let index = models_in(hub, kind)
                        .find(|&(_, candidate)| candidate == target)
                        .map(|(index, _)| index);
                    if let Some(index) = index {
                        hub.select(index, cx);
                    }
                });
            },
        ))
    }

    fn header(&self, cx: &mut Cx) -> gpui::Div {
        let device = self.hub.read(cx).shown();
        let (model, muted) = (device.model, device.muted());
        if !device.connected {
            return heading(
                ngine_core::t!("hyper.no_device"),
                ngine_core::t!("hyper.connect"),
            );
        }
        let (title, note, label) = match (model.kind, muted) {
            (Kind::Microphone, true) if device.muted_by_hand() => (
                ngine_core::t!("hyper.muted"),
                ngine_core::t!("hyper.touch", model.name),
                "",
            ),
            (Kind::Microphone, false) => (
                ngine_core::t!("hyper.active"),
                ngine_core::t!("hyper.audio", model.name),
                ngine_core::t!("hyper.mute"),
            ),
            (Kind::Microphone, true) => (
                ngine_core::t!("hyper.muted"),
                ngine_core::t!("hyper.no_audio", model.name),
                ngine_core::t!("hyper.unmute"),
            ),
            (_, false) => (model.name, status(device), ngine_core::t!("hyper.mute_mic")),
            (_, true) => (model.name, status(device), ngine_core::t!("hyper.unmute")),
        };
        let possible = model.has_microphone() && device.ready() && !device.muted_by_hand();
        let symbol = if muted { Icon::MicOff } else { Icon::Mic };
        heading(title, note).children(possible.then(|| {
            button("wycisz", symbol, label, muted, cx, move |panel, cx| {
                panel.edit(cx, |hub, _| hub.toggle_mute(model));
            })
        }))
    }

    fn card(&self, card: Card, cx: &mut Cx) -> AnyElement {
        match card {
            Card::Sound => self.sound(cx),
            Card::Polar => self.polar(cx),
            Card::Noise => self.noise(cx),
            Card::AutoOff => self.auto_off(cx),
            Card::Motion => self.motion(cx),
            Card::Lights => self.lights(cx),
        }
    }

    fn sound(&self, cx: &mut Cx) -> AnyElement {
        let device = self.hub.read(cx).shown();
        let (model, ready) = (device.model, device.ready());
        let (high_pass, sidetone) = (device.high_pass, device.sidetone);
        let (gain, volume) = (device.gain, device.volume);
        let second = second_slider(device);
        let headset = model.kind == Kind::Headset;
        let gain = slider(
            Slider::Gain,
            if headset {
                ngine_core::t!("hyper.mic_gain")
            } else {
                ngine_core::t!("hyper.sensitivity")
            },
            gain.map_or(0.0, |g| g.value),
            gain.map_or(String::new(), |g| decibels(g.db)),
            VOICE,
            gain.is_some(),
            self,
            cx,
        );
        let volume = second.then(|| {
            slider(
                Slider::Volume,
                if headset {
                    ngine_core::t!("hyper.volume")
                } else {
                    ngine_core::t!("hyper.jack")
                },
                volume.map_or(0.0, |v| v.value),
                volume.map_or(String::new(), |v| percent(v.value)),
                VOICE,
                volume.is_some(),
                self,
                cx,
            )
        });
        let mut sliders = vec![gain];
        // W słuchawkach głośność jest ważniejsza od czułości mikrofonu.
        sliders.splice(if headset { 0..0 } else { 1..1 }, volume);
        card(if headset {
            ngine_core::t!("hyper.sound")
        } else {
            ngine_core::t!("hyper.voice")
        })
        .children(sliders)
        .children(model.high_pass.then(|| {
            switch(
                "dudnienie",
                ngine_core::t!("hyper.rumble"),
                ngine_core::t!("hyper.rumble_help"),
                high_pass,
                ready,
                cx,
                |panel, cx| panel.edit(cx, |hub, _| hub.toggle_high_pass()),
            )
        }))
        .children(model.protocol.sidetone().then(|| {
            switch(
                "odsłuch",
                ngine_core::t!("hyper.sidetone"),
                ngine_core::t!("hyper.sidetone_hint"),
                sidetone,
                ready,
                cx,
                |panel, cx| panel.edit(cx, |hub, _| hub.toggle_sidetone()),
            )
        }))
        .into_any_element()
    }

    fn polar(&self, cx: &mut Cx) -> AnyElement {
        let device = self.hub.read(cx).shown();
        let (connected, model) = (device.connected, device.model);
        let by_hand = model.polar_by_hand();
        let current = device.polar.filter(|_| connected);
        let note = match current {
            Some(_) if by_hand => ngine_core::t!("hyper.dial"),
            Some(Polar::Cardioid) => ngine_core::t!("hyper.cardioid_hint"),
            Some(Polar::Omni) => ngine_core::t!("hyper.omni_hint"),
            Some(Polar::Bidirectional) => ngine_core::t!("hyper.bi_hint"),
            Some(Polar::Stereo) => ngine_core::t!("hyper.stereo_hint"),
            None => "",
        };
        let tiles = model.polars.iter().map(|&(_, polar)| {
            let name = match polar {
                Polar::Cardioid => ngine_core::t!("hyper.cardioid"),
                Polar::Omni => ngine_core::t!("hyper.omni"),
                Polar::Bidirectional => ngine_core::t!("hyper.bi"),
                Polar::Stereo => "Stereo",
            };
            let selected = current == Some(polar);
            let enabled = connected && !by_hand;
            polar_tile(polar, name, selected, enabled, cx, |panel, polar, cx| {
                panel.edit(cx, |hub, _| hub.set_polar(polar));
            })
        });
        card(ngine_core::t!("hyper.pattern"))
            .child(div().flex().gap_2().children(tiles))
            .child(hint(note).h(px(17.0)))
            .into_any_element()
    }

    fn noise(&self, cx: &mut Cx) -> AnyElement {
        let device = self.hub.read(cx).shown();
        let (current, ready) = (device.noise, device.ready());
        card(ngine_core::t!("hyper.noise"))
            .child(choices(
                current,
                &[
                    (Noise::Off, ngine_core::t!("hyper.off")),
                    (Noise::Cancel, ngine_core::t!("hyper.on")),
                    (Noise::Ambient, ngine_core::t!("hyper.ambient")),
                ],
                ready,
                cx,
                |panel, noise, cx| panel.edit(cx, |hub, _| hub.set_noise(noise)),
            ))
            .into_any_element()
    }

    fn auto_off(&self, cx: &mut Cx) -> AnyElement {
        let device = self.hub.read(cx).shown();
        let (current, ready) = (device.auto_off, device.ready());
        let names = [
            ngine_core::t!("hyper.never"),
            ngine_core::t!("hyper.ten"),
            ngine_core::t!("hyper.twenty"),
            ngine_core::t!("hyper.thirty"),
        ];
        let options: Vec<_> = AUTO_OFF.into_iter().zip(names).collect();
        card(ngine_core::t!("hyper.auto_off"))
            .child(choices(
                current,
                &options,
                ready,
                cx,
                |panel, minutes, cx| panel.edit(cx, |hub, _| hub.set_auto_off(minutes)),
            ))
            .into_any_element()
    }

    fn motion(&self, cx: &mut Cx) -> AnyElement {
        let device = self.hub.read(cx).shown();
        let model = device.model;
        let motion = device.settings.motion;
        let max = model.max_dpi.unwrap_or_default();
        const USUAL: Motion = Motion {
            dpi: 800,
            rate: 1000,
        };
        let Motion { dpi, rate } = motion.unwrap_or(USUAL);
        let on = motion.is_some();
        card(ngine_core::t!("hyper.motion"))
            .child(switch(
                "ruch",
                ngine_core::t!("hyper.manage"),
                ngine_core::t!("hyper.mouse_hint"),
                on,
                true,
                cx,
                |panel, cx| {
                    panel.edit(cx, |hub, cx| {
                        let motion = hub.shown().settings.motion;
                        hub.set_motion(cx, motion.xor(Some(USUAL)));
                    });
                },
            ))
            .child(slider(
                Slider::Dpi,
                ngine_core::t!("hyper.dpi"),
                dpi_ratio(dpi, max),
                format!("{dpi} DPI"),
                ACCENT,
                on,
                self,
                cx,
            ))
            .children(model.protocol.rate().then(|| {
                choices(
                    Some(rate),
                    &[
                        (125, "125 Hz"),
                        (250, "250 Hz"),
                        (500, "500 Hz"),
                        (1000, "1000 Hz"),
                    ],
                    on,
                    cx,
                    |panel, rate, cx| {
                        panel.edit(cx, |hub, cx| {
                            let motion = hub.shown().settings.motion;
                            hub.set_motion(cx, motion.map(|motion| Motion { rate, ..motion }));
                        });
                    },
                )
            }))
            .into_any_element()
    }

    fn lights(&self, cx: &mut Cx) -> AnyElement {
        let device = self.hub.read(cx).shown();
        let lighting = device.settings.lighting;
        let names = match device.model.kind {
            Kind::Microphone => [
                ngine_core::t!("hyper.zone_top"),
                ngine_core::t!("hyper.zone_bottom"),
            ],
            Kind::Keyboard => [
                ngine_core::t!("hyper.zone_left"),
                ngine_core::t!("hyper.zone_right"),
            ],
            _ => [
                ngine_core::t!("hyper.zone_first"),
                ngine_core::t!("hyper.zone_second"),
            ],
        };
        let lights = device.model.lights.as_ref();
        let color = lights.is_some_and(|lights| lights.color);
        let split = lights.is_some_and(|lights| lights.split());
        // Po jednej diodzie nie ma gdzie biec fala.
        let wave = lights.is_some_and(|lights| lights.leds.len() > 1);
        let single = !wave;
        let zones = device.settings.zones.for_mode(lighting.mode, single);
        let custom = zones.tint != Tint::Original;
        let lit = !matches!(lighting.mode, Mode::Device | Mode::Off);
        let modes: Vec<_> = Mode::ALL
            .into_iter()
            .filter(|mode| wave || *mode != Mode::Wave)
            .map(|mode| {
                let name = match mode {
                    Mode::Device => ngine_core::t!("hyper.device"),
                    Mode::Solid => ngine_core::t!("hyper.solid"),
                    Mode::Breathe => ngine_core::t!("hyper.breath"),
                    Mode::Wave => ngine_core::t!("hyper.wave"),
                    Mode::Desk => ngine_core::t!("hyper.desk"),
                    Mode::Off => ngine_core::t!("hyper.none"),
                };
                (mode, name)
            })
            .collect();
        card(ngine_core::t!("hyper.lighting"))
            .child(ngine_ui::widgets::tiles(
                "hyper-mode",
                lighting.mode,
                &modes,
                cx,
                |panel, mode, cx| {
                    panel.edit(cx, |hub, cx| hub.set_lighting(cx, |l| l.mode = mode));
                },
            ))
            .children((lighting.mode == Mode::Desk).then(|| hint(ngine_core::desk::hint())))
            .children((color && lit).then(|| {
                let palettes: Vec<_> = Tint::options()
                    .into_iter()
                    .filter(|(tint, _)| {
                        !(single && lighting.mode == Mode::Solid && *tint == Tint::Dual)
                    })
                    .collect();
                ngine_ui::widgets::tiles(
                    "hyper-palette",
                    zones.tint,
                    &palettes,
                    cx,
                    |panel, tint, cx| {
                        panel.edit(cx, |hub, cx| {
                            hub.edit_lights(cx, |settings| settings.zones.tint = tint)
                        });
                    },
                )
            }))
            .children(
                (lit && color && single && zones.tint == Tint::Gradient)
                    .then(|| hint(ngine_core::t!("hyper.single_mix"))),
            )
            .children(split.then(|| {
                let note = if lit {
                    ""
                } else {
                    ngine_core::t!("hyper.zone_hint")
                };
                switch(
                    "hyper-zones",
                    if custom {
                        ngine_core::t!("hyper.zone_brightness")
                    } else {
                        ngine_core::t!("hyper.zones")
                    },
                    note,
                    zones.enabled,
                    lit,
                    cx,
                    |panel, cx| {
                        panel.edit(cx, |hub, cx| {
                            hub.edit_lights(cx, |settings| {
                                settings.zones.enabled = !settings.zones.enabled
                            });
                        })
                    },
                )
            }))
            .children((color && lit).then(|| {
                let (effect, background) = lighting.palette(color);
                let foreground = color_field(
                    "hyper-color",
                    effect,
                    self,
                    cx,
                    |panel, Rgb(r, g, b), cx| {
                        panel.edit(cx, |hub, cx| hub.set_lighting(cx, |l| l.color = [r, g, b]));
                    },
                );
                row()
                    .gap_4()
                    .flex_wrap()
                    .child(labeled(
                        if custom {
                            ngine_core::t!("hub.tint.primary")
                        } else if zones.enabled {
                            names[0]
                        } else {
                            ngine_core::t!("hyper.color")
                        },
                        foreground,
                    ))
                    .children((custom || zones.enabled).then(|| {
                        let [r, g, b] = zones.second;
                        labeled(
                            if custom {
                                ngine_core::t!("hub.tint.secondary")
                            } else {
                                names[1]
                            },
                            color_field(
                                "hyper-zone-color",
                                Rgb(r, g, b),
                                self,
                                cx,
                                |panel, Rgb(r, g, b), cx| {
                                    panel.edit(cx, |hub, cx| {
                                        hub.edit_lights(cx, |settings| {
                                            settings.zones.second = [r, g, b];
                                        })
                                    });
                                },
                            ),
                        )
                    }))
                    .children(lighting.mode.animated().then(|| {
                        background_field(
                            "hyper-background",
                            background,
                            self,
                            cx,
                            |panel, Rgb(r, g, b), cx| {
                                panel.edit(cx, |hub, cx| {
                                    hub.set_lighting(cx, |l| l.background = [r, g, b])
                                });
                            },
                        )
                    }))
            }))
            .children(lit.then(|| local_preview(lighting, color, zones, single)))
            .children((lit && zones.enabled).then(|| {
                let mut levels = row().gap_4();
                for (zone, title) in names.into_iter().enumerate() {
                    let value = zones.levels[zone] as f32 / 100.;
                    let control = slider(
                        Slider::Zone(zone),
                        title,
                        value,
                        percent(value),
                        ACCENT,
                        true,
                        self,
                        cx,
                    );
                    levels = levels.child(div().flex_1().min_w_0().child(control));
                }
                levels
            }))
            .child(slider(
                Slider::Brightness,
                ngine_core::t!("hyper.brightness"),
                lighting.brightness,
                percent(lighting.brightness),
                ACCENT,
                lit,
                self,
                cx,
            ))
            .child(slider(
                Slider::Speed,
                ngine_core::t!("hyper.speed"),
                lighting.speed,
                percent(lighting.speed),
                ACCENT,
                lighting.mode.animated()
                    && (lighting.mode != Mode::Desk || zones.tint == Tint::Dual),
                self,
                cx,
            ))
            .into_any_element()
    }

    fn program(&self, cx: &mut Cx) -> AnyElement {
        let autostart = self.hub.read(cx).autostart;
        card(ngine_core::t!("hyper.app"))
            .child(switch(
                "autostart",
                ngine_core::t!("hyper.autostart"),
                ngine_core::t!("hyper.tray_start"),
                autostart,
                true,
                cx,
                |panel, cx| panel.edit(cx, |hub, _| hub.toggle_autostart()),
            ))
            .into_any_element()
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.program {
            let page = panel_page()
                .child(heading(ngine_core::t!("hyper.app"), "HyperX"))
                .child(self.program(cx));
            return panel_layout(self.navigation(cx), "program", page);
        }
        let device = self.hub.read(cx).shown();
        if let Some(kind) = self.filter
            && (!visible(device.model, device.connected, kind)
                || !matches_instance(&device.target, self.instance.as_deref())
                || !device.target.alive())
        {
            self.displayed = None;
            self.controls.menu = None;
            self.controls.dragging = None;
            let page = panel_page().child(heading(
                ngine_core::t!("hyper.no_device"),
                ngine_core::t!("hyper.connect"),
            ));
            return device_page(kind.id(), page);
        }
        if self.displayed.as_ref() != Some(&device.target) {
            self.controls.menu = None;
            self.controls.dragging = None;
            self.displayed = Some(device.target.clone());
        }
        let name = device.key.clone();
        let columns = cards(device)
            .into_iter()
            .filter(|names| !names.is_empty())
            .map(|names| {
                let items = names.into_iter().map(|name| self.card(name, cx));
                column().flex_1().min_w_0().gap_4().children(items)
            })
            .collect::<Vec<_>>();
        let page = panel_page()
            .children(self.model_picker(cx))
            .child(self.header(cx))
            .when(self.hub.read(cx).shared_rgb(), |page| {
                page.child(ngine_ui::widgets::banner(ngine_core::t!(
                    "hub.sync.override"
                )))
            })
            .child(div().flex().items_start().gap_4().children(columns));
        if self.filter.is_some() {
            device_page(name, page)
        } else {
            panel_layout(self.navigation(cx), name, page)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_page_waits_for_requested_instance_after_disconnect() {
        let model = crate::protocol::named("Pulsefire Haste 2");
        let a = Target::new(model, "a", "path-a");
        let b = Target::new(model, "b", "path-b");
        assert!(matches_instance(&a, None));
        assert!(matches_instance(&a, Some("a")));
        assert!(!matches_instance(&b, Some("a")));
        let again = Target::new(model, "a", "path-a");
        assert!(matches_instance(&again, Some("a")));
        assert_ne!(a, again);
    }

    #[test]
    fn device_page_filters_stale_and_unrelated_models_after_hotplug() {
        let models = crate::models::MODELS;
        let mic = models.iter().find(|m| m.kind == Kind::Microphone).unwrap();
        let mice: Vec<_> = models
            .iter()
            .filter(|m| m.kind == Kind::Mouse)
            .take(2)
            .collect();
        let list = |first, second| {
            [(mic, true), (mice[0], first), (mice[1], second)]
                .into_iter()
                .filter(|&(model, connected)| visible(model, connected, DeviceKind::Mouse))
                .map(|(model, _)| model)
                .collect::<Vec<_>>()
        };
        assert!(list(false, false).is_empty());
        assert_eq!(list(true, false), vec![mice[0]]);
        assert_eq!(list(true, true), mice);
        assert_eq!(list(false, true), vec![mice[1]]);
    }

    #[test]
    fn dpi_slider_reaches_both_ends() {
        for (max, step) in [(26000, 50.0), (16000, 100.0), (12000, 50.0)] {
            assert_eq!(dpi_at(0.0, max, step), 200);
            assert_eq!(dpi_at(1.0, max, step), max);
            for dpi in [400, 800, 1600, 3200] {
                assert_eq!(dpi_at(dpi_ratio(dpi, max), max, step), dpi);
            }
        }
    }
}
