//! Okno panelu.

use gpui::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, prelude::*, px, rgb,
};

use crate::audio::Side;
use crate::devices::{Charge, Kind, Noise, Polar};
use crate::hub::{Device, Hub};
use crate::lighting::{Color, Mode};
use crate::protocol::{AUTO_OFF, Dpi, Motion, Protocol};
use crate::widgets::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slider {
    Gain,
    Volume,
    Brightness,
    Speed,
    Dpi,
}

pub struct Panel {
    hub: Entity<Hub>,
    controls: Controls<Self>,
}

const COLORS: &[(&str, Color)] = &[
    ("czerwony", [255, 0, 0]),
    ("pomarańczowy", [255, 80, 0]),
    ("żółty", [255, 190, 0]),
    ("zielony", [0, 255, 40]),
    ("błękitny", [0, 210, 255]),
    ("niebieski", [0, 60, 255]),
    ("fioletowy", [140, 0, 255]),
    ("różowy", [255, 0, 130]),
    ("biały", [255, 255, 255]),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Card {
    /// Dźwięk mikrofonu albo słuchawek.
    Sound,
    Polar,
    Noise,
    AutoOff,
    Motion,
    Lights,
    Program,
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
    right.push(Card::Program);
    [left, right]
}

/// Mikrofon może nie mieć wyjścia na słuchawki.
fn second_slider(device: &Device) -> bool {
    device.model.kind == Kind::Headset || device.volume.is_some()
}

const TABS: f32 = 48.0;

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

pub fn mount(hub: Entity<Hub>, cx: &mut App) -> gpui::AnyView {
    cx.new(|cx| {
        cx.observe(&hub, |_, _, cx| cx.notify()).detach();
        Panel {
            hub,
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

fn symbol(kind: Kind) -> Icon {
    match kind {
        Kind::Microphone => Icon::Mic,
        Kind::Headset => Icon::Headphones,
        Kind::Mouse => Icon::Mouse,
        Kind::Mousepad => Icon::Mousepad,
        Kind::Keyboard => Icon::Keyboard,
    }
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
            change(hub, cx);
            cx.notify();
        });
    }

    pub fn slide(&mut self, slider: Slider, value: f32, cx: &mut Cx) {
        self.edit(cx, |hub, cx| match slider {
            Slider::Gain => hub.set_level(Side::Gain, value),
            Slider::Volume => hub.set_level(Side::Volume, value),
            Slider::Brightness => hub.set_lighting(cx, |l| l.brightness = value),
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

    fn tabs(&self, cx: &mut Cx) -> Option<impl IntoElement + use<>> {
        let hub = self.hub.read(cx);
        if hub.devices.len() < 2 {
            return None;
        }
        let selected = hub.selected;
        let models: Vec<_> = hub.devices.iter().map(|device| device.model).collect();
        let tabs = models.into_iter().enumerate().map(|(index, model)| {
            let chosen = index == selected;
            tab(
                index,
                symbol(model.kind),
                model.name,
                chosen,
                cx,
                |panel, index, cx| {
                    panel.edit(cx, |hub, cx| hub.select(index, cx));
                },
            )
        });
        Some(
            row()
                .flex_none()
                .h(px(TABS))
                .gap_1()
                .px_3()
                .pb_1()
                .bg(rgb(SIDEBAR))
                .children(tabs),
        )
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
            Card::Program => self.program(cx),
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
        let lights = device.model.lights.as_ref();
        let color = lights.is_some_and(|lights| lights.color);
        // Po jednej diodzie nie ma gdzie biec fala.
        let wave = lights.is_some_and(|lights| lights.leds.len() > 1);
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
            .child(choices(
                Some(lighting.mode),
                &modes,
                true,
                cx,
                |panel, mode, cx| {
                    panel.edit(cx, |hub, cx| hub.set_lighting(cx, |l| l.mode = mode));
                },
            ))
            .children((lighting.mode == Mode::Desk).then(|| hint(ngine_core::desk::hint())))
            .children(color.then(|| {
                swatches(lighting.color, COLORS, lit, cx, |panel, color, cx| {
                    panel.edit(cx, |hub, cx| hub.set_lighting(cx, |l| l.color = color));
                })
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
                lighting.mode.animated() && lighting.mode != Mode::Desk,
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
        let columns = cards(self.hub.read(cx).shown()).map(|names| {
            let cards: Vec<_> = names.into_iter().map(|name| self.card(name, cx)).collect();
            column().flex_1().min_w_0().gap_4().children(cards)
        });
        let page = column()
            .gap_4()
            .p_6()
            .child(self.header(cx))
            .child(div().flex().items_start().gap_4().children(columns));
        column()
            .size_full()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .text_sm()
            .font_family("Segoe UI")
            .children(self.tabs(cx))
            .child(
                div()
                    .id("strona")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(page),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
