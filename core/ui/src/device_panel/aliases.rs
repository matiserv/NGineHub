//! Edycja wyłącznie nazwy wyświetlanej. Kolor, liczba LED i kolejność
//! bajtów w pakiecie urządzenia pozostają niezależne od nazw.
use super::{Device, Panel, Target, light};
use crate::{Integration, field::text_field, widgets::*};
use gpui::{App, Context, Div, SharedString, prelude::*, rgb};
use ngine_core::{
    device::{LightZone, Setting},
    lights::{
        Spot,
        aliases::{self, Names},
    },
    openrgb::LedZone,
    t,
};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Aliases {
    pub zones: Arc<[LedZone]>,
    names: Names,
    // Podglądy demonstracyjne nie odczytują ani nie zapisują ustawień użytkownika.
    isolated: bool,
    edit: Option<Edit>,
    failed: bool,
    saving: bool,
}

struct Edit {
    key: String,
    draft: String,
    saved: bool,
}

impl Aliases {
    pub fn open(integration: &Integration, device: &Device, cx: &App) -> Self {
        let isolated = (integration.isolated)();
        let data = if isolated || device.instance.trim().is_empty() {
            Ok(Names::default())
        } else {
            aliases::load(&light::key(device))
        };
        Self {
            zones: crate::hardware::zones(integration, device, cx),
            failed: data.is_err(),
            names: data.unwrap_or_default(),
            edit: None,
            isolated,
            saving: false,
        }
    }

    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }
    pub fn has_custom(&self) -> bool {
        !self.names.is_empty()
    }

    fn output(&self, name: &str) -> String {
        self.names
            .get(&physical(name))
            .cloned()
            .unwrap_or_else(|| name.to_owned())
    }
    fn spot(&self, n: usize, spot: &Spot) -> String {
        if let Some(zone) = self
            .zones
            .iter()
            .find(|zone| n >= zone.start && n - zone.start < zone.count)
        {
            let label = self.output(&zone.name);
            if zone.count > 1 && !self.names.contains_key(&physical(&zone.name)) {
                return format!("{label} {}", n - zone.start + 1);
            }
            return label;
        }
        let (key, default) = spot_name(n, spot);
        self.names.get(&key).cloned().unwrap_or(default)
    }
    fn select(&mut self, key: String) {
        let draft = self.names.get(&key).cloned().unwrap_or_default();
        self.edit = Some(Edit {
            key,
            draft,
            saved: false,
        });
    }
}

// Strefy z SDK zmieniają indeks początkowy po zmianie długości wcześniejszego
// złącza. Trzymamy nazwę fizycznego złącza, także gdy jest puste.
fn physical(name: &str) -> String {
    format!("output/{name}")
}

fn direct(zone: LightZone) -> String {
    match zone {
        LightZone::Extra(n) => format!("zone/{n}"),
        _ => format!("zone/{zone:?}"),
    }
}

fn spot_name(n: usize, spot: &Spot) -> (String, String) {
    match spot.name {
        Some(zone) => (direct(zone), Setting::ZoneColour(zone).label()),
        None => (format!("zone/{}", n + 1), t!("device.zone.extra", n + 1)),
    }
}

impl Panel {
    pub(super) fn physical_zones(&self) -> &[LedZone] {
        &self.aliases.zones
    }

    pub(super) fn zone_title(&self, name: &str) -> String {
        self.aliases.output(name)
    }

    pub(super) fn zone_label(&self, n: usize, spot: &Spot) -> String {
        if self.light.outputs.fusion
            && let Some(port) = self.light.outputs.ports.get(n)
        {
            return self
                .aliases
                .names
                .get(&port.id)
                .cloned()
                .unwrap_or_else(|| port.title(self.light.outputs.logo == Some(n)));
        }
        self.aliases.spot(n, spot)
    }

    pub(super) fn loose_alias(&self, n: usize) -> Option<String> {
        let spot = self.light.lights.as_ref()?.shape.spots().get(n)?;
        let key = self
            .physical_zones()
            .iter()
            .find(|zone| n >= zone.start && n - zone.start < zone.count)
            .map(|zone| physical(&zone.name))
            .unwrap_or_else(|| spot_name(n, spot).0);
        self.aliases.names.get(&key).cloned()
    }

    pub(super) fn setting_label(&self, setting: Setting) -> String {
        if let Setting::ZoneColour(zone) = setting
            && let Some(alias) = self.aliases.names.get(&direct(zone))
        {
            return alias.clone();
        }
        setting.label()
    }
}

impl Panel {
    // Otwarty edytor przechwytuje wybór podpisu. Kliknięcie strefy w celu
    // zmiany jej nazwy nie może namalować na niej koloru.
    pub(super) fn select_output_alias(&mut self, index: usize) -> bool {
        if !self.aliases.editing() {
            return false;
        }
        if let Some(zone) = self.physical_zones().get(index) {
            self.select_alias(physical(&zone.name));
        }
        true
    }

    pub(super) fn pick_zone(&mut self, n: usize) {
        if !self.aliases.editing() {
            self.light.paint_zone(n as u16);
            return;
        }
        if let Some(i) = self
            .physical_zones()
            .iter()
            .position(|z| n >= z.start && n - z.start < z.count)
        {
            self.select_output_alias(i);
        } else if let Some(spot) = self
            .light
            .lights
            .as_ref()
            .and_then(|l| l.shape.spots().get(n))
        {
            self.select_alias(spot_name(n, spot).0);
        }
    }

    fn select_alias(&mut self, key: String) {
        self.field = None;
        self.menu = None;
        self.aliases.select(key);
    }

    pub(super) fn pick_target(&mut self, target: Target) {
        self.picked = Some(target);
        if self.aliases.editing()
            && let Target::Zone(zone) = target
        {
            self.select_alias(direct(zone));
        }
    }

    fn save_alias(&mut self, reset: bool, cx: &mut Context<Self>) {
        let Some(edit) = self.aliases.edit.as_ref() else {
            return;
        };
        if self.aliases.saving || (!reset && !aliases::valid(&edit.draft)) {
            return;
        }
        let key = edit.key.clone();
        let draft = edit.draft.clone();
        let name = (!reset).then(|| draft.trim().to_owned());
        let device = self.light.key.clone();
        let simulated = self.aliases.isolated.then(|| self.aliases.names.clone());
        self.field = None;
        self.aliases.saving = true;
        cx.spawn(async move |panel, cx| {
            let result = if let Some(mut map) = simulated {
                if let Some(name) = name {
                    map.insert(key.clone(), name);
                } else {
                    map.remove(&key);
                }
                Ok(map)
            } else {
                let key = key.clone();
                cx.background_spawn(async move { aliases::rename(&device, &key, name.as_deref()) })
                    .await
            };
            let _ = panel.update(cx, |panel, cx| {
                let editor = &mut panel.aliases;
                editor.saving = false;
                editor.failed = result.is_err();
                if let Ok(names) = result {
                    editor.names = names;
                    if let Some(edit) = &mut editor.edit
                        && edit.key == key
                        && edit.draft == draft
                    {
                        edit.draft = editor.names.get(&key).cloned().unwrap_or_default();
                        edit.saved = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn alias_key(&mut self, event: &gpui::KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let active = self
            .field
            .as_ref()
            .is_some_and(|field| field.id.as_ref() == self.id("zone-name"));
        if !active {
            return false;
        }
        match event.keystroke.key.as_str() {
            "enter" => self.save_alias(false, cx),
            "escape" => {
                self.field = None;
                self.aliases.edit = None;
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn zone_options(&self, targets: &[Target]) -> Vec<(String, String)> {
        let mut options = Vec::new();
        if self.physical_zones().is_empty() {
            if let Some(lights) = &self.light.lights {
                for (n, spot) in lights
                    .shape
                    .spots()
                    .iter()
                    .enumerate()
                    .filter(|(n, spot)| spot.key.is_none() && self.light.visible(*n))
                {
                    options.push(spot_name(n, spot));
                }
            }
        } else {
            for (i, zone) in self.physical_zones().iter().enumerate() {
                if zone.count > 0 && !self.light.visible(zone.start) {
                    continue;
                }
                let title = if self.light.outputs.fusion {
                    self.light
                        .outputs
                        .ports
                        .get(i)
                        .map(|p| p.title(self.light.outputs.logo == Some(i)))
                        .unwrap_or_else(|| zone.name.clone())
                } else {
                    zone.name.clone()
                };
                options.push((physical(&zone.name), title));
            }
        }
        for &target in targets {
            if let Target::Zone(zone) = target {
                options.push((direct(zone), Setting::ZoneColour(zone).label()));
            }
        }
        let mut unique = std::collections::BTreeSet::new();
        options.retain(|(key, _)| unique.insert(key.clone()));
        options
    }

    pub(super) fn zone_controls(&self, targets: &[Target], cx: &mut Context<Self>) -> Option<Div> {
        if self.device.instance.trim().is_empty() {
            return None;
        }
        let outputs = self.physical_zones();
        let spots = self
            .light
            .lights
            .as_ref()
            .map_or(&[][..], |l| l.shape.spots());
        let first = self
            .light
            .zone_detail
            .and_then(|(i, _)| outputs.get(i))
            .filter(|z| z.count == 0 || self.light.visible(z.start))
            .or_else(|| {
                outputs
                    .iter()
                    .find(|z| z.count == 0 || self.light.visible(z.start))
            })
            .map(|z| physical(&z.name))
            .or_else(|| {
                spots
                    .iter()
                    .enumerate()
                    .find(|(n, s)| s.key.is_none() && self.light.visible(*n))
                    .map(|(n, s)| spot_name(n, s).0)
            })
            .or_else(|| {
                self.picked
                    .iter()
                    .chain(targets.iter())
                    .find_map(|t| match t {
                        Target::Zone(zone) if targets.contains(t) => Some(direct(*zone)),
                        _ => None,
                    })
            })?;
        let Some(edit) = &self.aliases.edit else {
            return Some(
                row()
                    .gap_3()
                    .child(button_with(
                        self.id("zone-edit"),
                        Icon::Text,
                        t!("zone_aliases.edit"),
                        true,
                        cx,
                        move |panel, _| panel.select_alias(first.clone()),
                    ))
                    .child(hint(t!("zone_aliases.hint"))),
            );
        };
        let options = self.zone_options(targets);
        let selected = options.iter().position(|(id, _)| id == &edit.key);
        let labels: Vec<SharedString> = options
            .iter()
            .map(|(id, name)| match self.aliases.names.get(id) {
                Some(alias) => format!("{alias} · {name}").into(),
                None => name.clone().into(),
            })
            .collect();
        let current = selected
            .map(|i| labels[i].clone())
            .unwrap_or_else(|| "—".into());
        let choose = select(
            self.id("zone-options"),
            t!("zone_aliases.zone"),
            current,
            labels,
            self,
            cx,
            move |panel, n, _| panel.select_alias(options[n].0.clone()),
        );
        let field = text_field(
            self.id("zone-name"),
            &edit.draft,
            t!("zone_aliases.example"),
            self,
            cx,
            |panel, text, _| {
                if let Some(edit) = &mut panel.aliases.edit {
                    edit.draft = text;
                    edit.saved = false;
                }
            },
        );
        let saved = self.aliases.names.get(&edit.key);
        let valid = aliases::valid(&edit.draft);
        let ready = selected.is_some() && !self.aliases.saving;
        let save = button_with(
            self.id("zone-save"),
            Icon::Save,
            t!("zone_aliases.save"),
            ready && valid && saved.map(String::as_str) != Some(edit.draft.trim()),
            cx,
            |panel, cx| panel.save_alias(false, cx),
        );
        let reset = button_with(
            self.id("zone-reset"),
            Icon::Undo,
            t!("zone_aliases.reset"),
            ready && saved.is_some(),
            cx,
            |panel, cx| panel.save_alias(true, cx),
        );
        let close = icon_button(
            self.id("zone-close"),
            Icon::Close,
            t!("zone_aliases.close"),
            true,
            cx,
            |panel, _| {
                panel.aliases.edit = None;
                panel.field = None;
                panel.menu = None;
            },
        );
        let message = if self.aliases.failed {
            warning(t!("zone_aliases.failed"))
        } else if !valid && !edit.draft.is_empty() {
            warning(t!("zone_aliases.invalid", aliases::LIMIT))
        } else if edit.saved {
            hint(if saved.is_some() {
                t!("zone_aliases.saved")
            } else {
                t!("zone_aliases.restored")
            })
            .text_color(rgb(GOOD))
        } else {
            hint(t!("zone_aliases.hint"))
        };
        Some(
            card_with(t!("zone_aliases.title"), close)
                .child(
                    row()
                        .gap_3()
                        .child(column().flex_1().min_w_0().child(choose))
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .child(labeled(t!("zone_aliases.name"), field)),
                        ),
                )
                .child(
                    row()
                        .gap_2()
                        .flex_wrap()
                        .child(save)
                        .child(reset)
                        .child(message),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outputs(first: usize) -> Arc<[LedZone]> {
        Arc::from([
            LedZone {
                name: "D_LED1".into(),
                start: 0,
                count: first,
            },
            LedZone {
                name: "D_LED2".into(),
                start: first,
                count: 14,
            },
        ])
    }

    #[test]
    fn alias_uses_physical_connector_even_when_the_first_strip_was_empty() {
        let mut data = Aliases {
            zones: outputs(0),
            ..Default::default()
        };
        data.names.insert(physical("D_LED1"), "Wentylatory".into());
        data.names.insert(physical("D_LED2"), "Obudowa".into());
        let led = Spot::new(0.5, 0.5);
        assert_eq!(data.output("D_LED1"), "Wentylatory");
        assert_eq!(data.spot(0, &led), "Obudowa");
        data.zones = outputs(12);
        assert_eq!(data.spot(0, &led), "Wentylatory");
        assert_eq!(data.spot(11, &led), "Wentylatory");
        assert_eq!(data.spot(12, &led), "Obudowa");
        data.zones = outputs(0);
        assert_eq!(data.spot(0, &led), "Obudowa");
        assert_eq!(data.zones[1].name, "D_LED2");
    }

    #[test]
    fn alias_replaces_the_whole_translated_caption_without_renaming_other_leds() {
        let mut data = Aliases::default();
        let spot = Spot::new(0.5, 0.5);
        let first = direct(LightZone::Extra(1));
        assert_eq!(
            data.spot(0, &spot),
            Setting::ZoneColour(LightZone::Extra(1)).label()
        );
        data.names.insert(first.clone(), "Wentylatory".into());
        assert_eq!(data.spot(0, &spot), "Wentylatory");
        assert_eq!(data.spot(1, &spot), t!("device.zone.extra", 2));
        assert_eq!(data.spot(255, &spot), t!("device.zone.extra", 256));
        data.names.remove(&first);
        assert_eq!(data.spot(0, &spot), t!("device.zone.extra", 1));
    }

    #[test]
    fn alias_respects_named_leds_and_keeps_user_text_unchanged() {
        let mut data = Aliases::default();
        let spot = Spot::new(0.5, 0.5).named(LightZone::Wheel);
        data.names
            .insert(direct(LightZone::Wheel), "Moja rolka".into());
        assert_eq!(data.spot(2, &spot), "Moja rolka");
        assert_eq!(data.spot(0, &spot), "Moja rolka");
        assert_eq!(
            data.spot(0, &Spot::new(0.5, 0.5)),
            t!("device.zone.extra", 1)
        );
    }
}
