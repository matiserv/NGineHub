//! Edytory pod wspólnymi ustawieniami: stan na żywo, podświetlenie
//! sterowane z programu i autostart.

use gpui::{
    AnyElement, AnyView, App, Context, Entity, IntoElement, ParentElement, Render, Styled, Window,
    div, prelude::*, px,
};

use crate::Event;
use crate::config::Settings;
use crate::devices::{Charge, Kind, Lights, Model};
use crate::hid::Target;
use crate::hub::{Device, Hub, Order};
use crate::lighting::{Lighting, Mode, Zones};
use ngine_core::config::{Rgb, Tint};
use ngine_ui::{
    DeviceKind,
    field::FieldEditor,
    widgets::{
        ACCENT, Controls, background_field, banner, card, color_field, column, hex, hint, labeled,
        percent, row, select, slider, switch_enabled as switch, tiles,
    },
};

type Cx<'a> = Context<'a, Editor>;

const DISABLED: f32 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slider {
    Brightness,
    Zone(usize),
    Speed,
}

/// Stan i podświetlenie wybranej sztuki, zmieniane od razu, bez zapisu
/// do pamięci urządzenia.
struct Editor {
    hub: Entity<Hub>,
    kind: Option<DeviceKind>,
    instance: Option<String>,
    shown: Option<Target>,
    controls: Controls<Self>,
}

struct Program {
    hub: Entity<Hub>,
}

pub fn editors(
    hub: Entity<Hub>,
    kind: Option<DeviceKind>,
    instance: Option<String>,
    cx: &mut App,
) -> Vec<AnyView> {
    let mut views: Vec<AnyView> = vec![
        cx.new(|cx| {
            cx.observe(&hub, |_, _, cx| cx.notify()).detach();
            Editor {
                hub: hub.clone(),
                kind,
                instance,
                shown: None,
                controls: Controls::new(cx),
            }
        })
        .into(),
    ];
    // Ustawienia programu nie należą do żadnej kategorii sprzętu.
    if kind.is_none() {
        let program = cx.new(|cx| {
            cx.observe(&hub, |_, _, cx| cx.notify()).detach();
            Program { hub }
        });
        views.push(program.into());
    }
    views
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

impl std::ops::Deref for Editor {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}

impl std::ops::DerefMut for Editor {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

fn matches(target: &Target, kind: Option<DeviceKind>, instance: Option<&str>) -> bool {
    target.alive()
        && kind.is_none_or(|kind| kind == target.model.kind.into())
        && instance.is_none_or(|id| id == &*target.instance)
}

/// Dwie sztuki tego samego modelu różnią się numerem.
fn names(targets: &[Target]) -> Vec<gpui::SharedString> {
    targets
        .iter()
        .enumerate()
        .map(|(index, target)| {
            let name = target.model.name;
            let same = |other: &&Target| other.model.name == name;
            if targets.iter().filter(same).count() == 1 {
                return name.into();
            }
            let number = targets[..index].iter().filter(same).count() + 1;
            format!("{name} #{number}").into()
        })
        .collect()
}

/// Jedno zdanie o tym, co się teraz dzieje z urządzeniem.
fn status(device: &Device) -> String {
    if !device.awake {
        return match device.model.kind {
            Kind::Headset => ngine_core::t!("hyper.range"),
            Kind::Keyboard => ngine_core::t!("hyper.sleep_key"),
            _ => ngine_core::t!("hyper.sleep_mouse"),
        }
        .into();
    }
    let mut text = match (device.state.battery, device.state.charge) {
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
    if let Some(polar) = device.state.polar.filter(|_| device.model.polar_by_hand()) {
        text += &ngine_core::t!("hyper.dial", polar.label());
    }
    text
}

impl Editor {
    fn targets(&self, cx: &App) -> Vec<Target> {
        let devices = self.hub.read(cx).devices.iter();
        devices
            .filter(|device| matches(&device.target, self.kind, self.instance.as_deref()))
            .map(|device| device.target.clone())
            .collect()
    }

    fn edit(&self, cx: &mut Cx, change: impl FnOnce(&mut Settings)) {
        let Some(target) = &self.shown else {
            return;
        };
        self.hub.update(cx, |hub, cx| {
            hub.edit_lights(target, cx, change);
            cx.notify();
        });
    }

    fn slide(&mut self, slider: Slider, value: f32, cx: &mut Cx) {
        self.edit(cx, |settings| match slider {
            Slider::Brightness => settings.lighting.brightness = value,
            Slider::Speed => settings.lighting.speed = value,
            Slider::Zone(zone) => {
                settings.zones.levels[zone] = (value.clamp(0., 1.) * 100.).round() as u8;
            }
        });
    }

    fn slider(
        &self,
        kind: Slider,
        label: &'static str,
        value: f32,
        enabled: bool,
        cx: &mut Cx,
    ) -> gpui::Div {
        column()
            .when(!enabled, |view| view.opacity(DISABLED))
            .child(slider(
                format!("hyper-{kind:?}"),
                label,
                value,
                percent(value),
                ACCENT,
                self,
                cx,
                move |panel, value, cx| {
                    if enabled {
                        panel.slide(kind, value, cx);
                    }
                },
            ))
    }

    fn picker(&self, targets: Vec<Target>, cx: &mut Cx) -> Option<AnyElement> {
        if targets.len() < 2 {
            return None;
        }
        let names = names(&targets);
        let current = targets
            .iter()
            .position(|target| Some(target) == self.shown.as_ref())?;
        Some(select(
            "hyper-model",
            ngine_core::t!("hyper.model"),
            names[current].clone(),
            names,
            self,
            cx,
            move |panel, selected, _| panel.shown = targets.get(selected).cloned(),
        ))
    }

    fn status(&self, look: &Look, picker: Option<AnyElement>, cx: &mut Cx) -> gpui::Div {
        // Rozdzielczość włącza wspólny panel. Tu można z niej zrezygnować.
        let managed = look.settings.motion.is_some().then(|| {
            switch(
                "hyper-motion",
                ngine_core::t!("hyper.manage"),
                ngine_core::t!("hyper.mouse_hint"),
                true,
                true,
                cx,
                Self::release_motion,
            )
        });
        card(look.model.name)
            .children(picker)
            .child(hint(look.status.clone()))
            .children(managed)
    }

    fn release_motion(&mut self, cx: &mut Cx) {
        let Some(target) = self.shown.clone() else {
            return;
        };
        self.hub.update(cx, |hub, cx| {
            hub.apply(Event::Order(target, Order::Motion(None)), cx);
            cx.notify();
        });
    }

    fn lights(&self, look: &Look, lights: &'static Lights, cx: &mut Cx) -> gpui::Div {
        let palette = Palette::new(look, lights);
        let lighting = palette.lighting;
        card(ngine_core::t!("hyper.lighting"))
            .child(hint(ngine_core::t!("hyper.live_hint")))
            .child(self.modes(&palette, cx))
            .children((lighting.mode == Mode::Desk).then(|| hint(ngine_core::desk::hint())))
            .children(palette.colourful().then(|| self.tints(&palette, cx)))
            .children(
                palette
                    .mixed()
                    .then(|| hint(ngine_core::t!("hyper.single_mix"))),
            )
            .children(lights.split().then(|| self.zone_switch(&palette, cx)))
            .children(palette.colourful().then(|| self.colours(&palette, cx)))
            .children(
                palette
                    .lit
                    .then(|| local_preview(lighting, lights.color, palette.zones, palette.single)),
            )
            .children((palette.lit && palette.zones.enabled).then(|| self.levels(&palette, cx)))
            .child(self.slider(
                Slider::Brightness,
                ngine_core::t!("hyper.brightness"),
                lighting.brightness,
                palette.lit,
                cx,
            ))
            .child(self.slider(
                Slider::Speed,
                ngine_core::t!("hyper.speed"),
                lighting.speed,
                palette.has_speed(),
                cx,
            ))
    }

    fn modes(&self, palette: &Palette, cx: &mut Cx) -> AnyElement {
        let names = [
            (Mode::Device, ngine_core::t!("hyper.device")),
            (Mode::Solid, ngine_core::t!("hyper.solid")),
            (Mode::Breathe, ngine_core::t!("hyper.breath")),
            (Mode::Wave, ngine_core::t!("hyper.wave")),
            (Mode::Desk, ngine_core::t!("hyper.desk")),
            (Mode::Off, ngine_core::t!("hyper.none")),
        ];
        // Po jednej diodzie nie ma gdzie biec fala.
        let modes: Vec<_> = names
            .into_iter()
            .filter(|(mode, _)| !palette.single || *mode != Mode::Wave)
            .collect();
        tiles(
            "hyper-mode",
            palette.lighting.mode,
            &modes,
            cx,
            |panel, mode, cx| panel.edit(cx, |settings| settings.lighting.mode = mode),
        )
        .into_any_element()
    }

    fn tints(&self, palette: &Palette, cx: &mut Cx) -> AnyElement {
        let halves = !(palette.single && palette.lighting.mode == Mode::Solid);
        let tints: Vec<_> = Tint::options()
            .into_iter()
            .filter(|(tint, _)| halves || *tint != Tint::Dual)
            .collect();
        tiles(
            "hyper-palette",
            palette.zones.tint,
            &tints,
            cx,
            |panel, tint, cx| panel.edit(cx, |settings| settings.zones.tint = tint),
        )
        .into_any_element()
    }

    fn zone_switch(&self, palette: &Palette, cx: &mut Cx) -> AnyElement {
        let label = if palette.custom() {
            ngine_core::t!("hyper.zone_brightness")
        } else {
            ngine_core::t!("hyper.zones")
        };
        let note = if palette.lit {
            ""
        } else {
            ngine_core::t!("hyper.zone_hint")
        };
        switch(
            "hyper-zones",
            label,
            note,
            palette.zones.enabled,
            palette.lit,
            cx,
            |panel, cx| {
                panel.edit(cx, |settings| {
                    settings.zones.enabled = !settings.zones.enabled;
                });
            },
        )
    }

    fn colours(&self, palette: &Palette, cx: &mut Cx) -> gpui::Div {
        let (effect, background) = palette.lighting.palette(true);
        let [first, second] = palette.colour_names();
        let foreground = color_field("hyper-color", effect, self, cx, |panel, colour, cx| {
            let Rgb(r, g, b) = colour;
            panel.edit(cx, |settings| settings.lighting.color = [r, g, b]);
        });
        let paired = (palette.custom() || palette.zones.enabled).then(|| {
            let [r, g, b] = palette.zones.second;
            let current = Rgb(r, g, b);
            let field = color_field(
                "hyper-zone-color",
                current,
                self,
                cx,
                |panel, colour, cx| {
                    let Rgb(r, g, b) = colour;
                    panel.edit(cx, |settings| settings.zones.second = [r, g, b]);
                },
            );
            labeled(second, field)
        });
        let behind = palette.lighting.mode.animated().then(|| {
            background_field(
                "hyper-background",
                background,
                self,
                cx,
                |panel, colour, cx| {
                    let Rgb(r, g, b) = colour;
                    panel.edit(cx, |settings| settings.lighting.background = [r, g, b]);
                },
            )
        });
        row()
            .gap_4()
            .flex_wrap()
            .child(labeled(first, foreground))
            .children(paired)
            .children(behind)
    }

    fn levels(&self, palette: &Palette, cx: &mut Cx) -> gpui::Div {
        let mut levels = row().gap_4();
        for (zone, title) in palette.zone_names.into_iter().enumerate() {
            let value = palette.zones.levels[zone] as f32 / 100.;
            let control = self.slider(Slider::Zone(zone), title, value, true, cx);
            levels = levels.child(div().flex_1().min_w_0().child(control));
        }
        levels
    }
}

/// Kopia tego, co rysujemy. Kontrolki potrzebują `cx` na wyłączność.
struct Look {
    model: &'static Model,
    settings: Settings,
    status: String,
    shared_rgb: bool,
}

/// Podświetlenie wybranej sztuki razem z tym, na co pozwalają jej diody.
struct Palette {
    lighting: Lighting,
    zones: Zones,
    zone_names: [&'static str; 2],
    color: bool,
    /// Jedna dioda nie pokaże ani fali, ani dwóch połówek.
    single: bool,
    /// Program sam wysyła kolory.
    lit: bool,
}

impl Palette {
    fn new(look: &Look, lights: &Lights) -> Self {
        let lighting = look.settings.lighting;
        let single = lights.leds.len() == 1;
        Self {
            lighting,
            zones: look.settings.zones.for_mode(lighting.mode, single),
            zone_names: match look.model.kind {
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
            },
            color: lights.color,
            single,
            lit: !matches!(lighting.mode, Mode::Device | Mode::Off),
        }
    }

    fn colourful(&self) -> bool {
        self.color && self.lit
    }

    fn custom(&self) -> bool {
        self.zones.tint != Tint::Original
    }

    fn mixed(&self) -> bool {
        self.colourful() && self.single && self.zones.tint == Tint::Gradient
    }

    fn has_speed(&self) -> bool {
        self.lighting.mode.animated()
            && (self.lighting.mode != Mode::Desk || self.zones.tint == Tint::Dual)
    }

    fn colour_names(&self) -> [&'static str; 2] {
        if self.custom() {
            [
                ngine_core::t!("hub.tint.primary"),
                ngine_core::t!("hub.tint.secondary"),
            ]
        } else if self.zones.enabled {
            self.zone_names
        } else {
            [ngine_core::t!("hyper.color"), self.zone_names[1]]
        }
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let targets = self.targets(cx);
        let kept = self.shown.take().filter(|shown| targets.contains(shown));
        self.shown = kept.or_else(|| targets.first().cloned());
        let hub = self.hub.read(cx);
        let device = self.shown.as_ref().and_then(|target| hub.device(target));
        let Some(look) = device.map(|device| Look {
            model: device.model,
            settings: device.settings,
            status: status(device),
            shared_rgb: hub.shared_rgb(device),
        }) else {
            self.controls.menu = None;
            self.controls.dragging = None;
            return column();
        };
        let picker = self.picker(targets, cx);
        let overridden = look
            .shared_rgb
            .then(|| banner(ngine_core::t!("hub.sync.override")));
        let lights = look
            .model
            .lights
            .as_ref()
            .map(|lights| self.lights(&look, lights, cx));
        column()
            .gap_4()
            .child(self.status(&look, picker, cx))
            .children(overridden)
            .children(lights)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|panel, event: &gpui::KeyDownEvent, _, cx| {
                if panel.field_key(event, cx) {
                    cx.stop_propagation();
                }
            }))
    }
}

impl Render for Program {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let autostart = self.hub.read(cx).autostart;
        card(ngine_core::t!("hyper.app")).child(switch(
            "autostart",
            ngine_core::t!("hyper.autostart"),
            ngine_core::t!("hyper.tray_start"),
            autostart,
            true,
            cx,
            |panel, cx| {
                panel.hub.update(cx, |hub, cx| {
                    hub.toggle_autostart();
                    cx.notify();
                });
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::named;

    #[test]
    fn pinned_page_waits_for_requested_instance_after_disconnect() {
        let model = named("Pulsefire Haste 2");
        let a = Target::new(model, "a", "path-a");
        let b = Target::new(model, "b", "path-b");
        assert!(matches(&a, None, None));
        assert!(matches(&a, Some(DeviceKind::Mouse), Some("a")));
        assert!(!matches(&b, Some(DeviceKind::Mouse), Some("a")));
        assert!(!matches(&a, Some(DeviceKind::Keyboard), None));
    }

    #[test]
    fn identical_devices_get_numbers_and_the_rest_keep_plain_names() {
        let mouse = named("Pulsefire Haste 2");
        let targets = [
            Target::new(mouse, "a", ""),
            Target::new(named("QuadCast 2"), "b", ""),
            Target::new(mouse, "c", ""),
        ];
        assert_eq!(
            names(&targets),
            ["Pulsefire Haste 2 #1", "QuadCast 2", "Pulsefire Haste 2 #2"]
        );
    }
}
