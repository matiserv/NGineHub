//! One set of rows for the settings preview and the native surface.
use super::{
    Power,
    paint::{Line, Panel, Plot},
};
use crate::widgets::{ACCENT, CHAT, DANGER, GOOD, TEXT, TEXT_DIM, WARNING};
use ngine_core::{
    chatmix,
    device::Battery,
    moments::{Failure, Snapshot as Clips, Status},
    osd::{Layout, Widget},
    osd_sources::Snapshot,
    t,
};
use ngine_platform::moments::Window;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Values {
    pub devices: Snapshot,
    pub power: Option<(String, String, Battery, bool)>,
    pub clip: Option<(Status, u64, Option<Failure>)>,
}

fn choose<'a>(all: &'a [Power], key: Option<&str>) -> Option<&'a Power> {
    let mut options = all
        .iter()
        .filter(|v| key.map_or(v.headset, |id| id == v.key));
    let first = options
        .next()
        .or_else(|| (key.is_none() && all.len() == 1).then(|| &all[0]))?;
    options.next().is_none().then_some(first)
}

impl Values {
    pub fn live(
        devices: Snapshot,
        all: &[Power],
        clips: Option<&Clips>,
        target: &Window,
        layout: &Layout,
        now: Instant,
    ) -> Self {
        let power = choose(all, layout.battery.as_deref())
            .map(|p| (p.key.clone(), p.name.clone(), p.value, p.expires <= now));
        let clip = clips
            .filter(|c| c.config.games.iter().any(|g| g.matches(target)))
            .and_then(|c| {
                if c.paused {
                    return Some((Status::Paused, 0, None));
                }
                (c.target.as_ref() == Some(target)).then_some((
                    c.status,
                    c.buffered_ms / 1000,
                    c.error,
                ))
            });
        Self {
            devices,
            power,
            clip,
        }
    }
    fn low(&self, threshold: u8) -> Option<&str> {
        self.power.as_ref().and_then(|(key, _, battery, stale)| {
            (!stale && battery.charging != Some(true) && battery.percent <= threshold)
                .then_some(key.as_str())
        })
    }

    fn lines(&self, widget: Widget, threshold: u8, out: &mut Vec<Line>) {
        let d = &self.devices;
        let unavailable = |name| Line::new(name, "—", TEXT_DIM);
        match widget {
            Widget::Battery => {
                let Some((_, name, level, stale)) = &self.power else {
                    out.push(unavailable(t!("osd.battery")));
                    return;
                };
                let (suffix, color) = if *stale {
                    (t!("osd.stale"), TEXT_DIM)
                } else if level.charging == Some(true) {
                    (t!("osd.charging"), GOOD)
                } else if level.percent <= threshold {
                    (t!("osd.low"), WARNING)
                } else {
                    ("", TEXT)
                };
                out.push(Line::new(
                    name,
                    format!("{}% {suffix}", level.percent).trim_end(),
                    color,
                ))
            }
            Widget::Profile => {
                if d.profiles.is_empty() {
                    out.push(unavailable(t!("osd.profile")));
                }
                for (module, profile) in d.profiles.iter().take(6) {
                    out.push(Line::new(module, profile, ACCENT));
                }
                if d.profiles.len() > 6 {
                    out.push(Line::new(
                        t!("osd.profile"),
                        format!("+{}", d.profiles.len() - 6),
                        TEXT_DIM,
                    ));
                }
            }
            Widget::Microphone => {
                for (title, state) in [
                    (
                        d.hardware_source
                            .as_deref()
                            .unwrap_or(t!("osd.headset_mic")),
                        d.hardware_mic,
                    ),
                    ("AudioNGine · Mic", d.audio_mic),
                ] {
                    out.push(match state {
                        Some(true) => Line::new(title, t!("osd.muted"), WARNING),
                        Some(false) => Line::new(title, t!("osd.open"), GOOD),
                        None => unavailable(title),
                    });
                }
            }
            Widget::ChatMix => {
                let Some(s) = d.chatmix.filter(|s| s.audio_enabled) else {
                    out.push(unavailable("ChatMix"));
                    return;
                };
                let source = match s.source {
                    chatmix::Source::Slider => t!("osd.slider"),
                    chatmix::Source::Dial => t!("osd.dial"),
                };
                let n = s.balance.clamp(-100, 100);
                let mut line = Line::new(
                    format!("ChatMix · {source}"),
                    if n == 0 { "0".into() } else { format!("{n:+}") },
                    if n > 0 { CHAT } else { ACCENT },
                );
                line.plot = Plot::Balance(n);
                out.push(line);
            }
            Widget::Clips => {
                let Some((status, seconds, error)) = self.clip else {
                    out.push(unavailable("momentsNgine"));
                    return;
                };
                let (text, color) = match (status, error) {
                    (_, Some(_)) | (Status::Failed, _) => (t!("osd.error").to_owned(), DANGER),
                    (Status::Buffering, _) => (format!("{} {seconds} s", t!("osd.buffer")), GOOD),
                    _ => (crate::moments::label(status).to_owned(), TEXT),
                };
                out.push(Line::new("momentsNgine", text, color));
            }
        }
    }
}

/// Each widget owns one transient. Frequent dial changes replace the content
/// and extend its deadline. Alerts are scoped to exactly one foreground HWND.
#[derive(Default)]
pub(super) struct Display {
    previous: Option<Values>,
    until: Vec<(Widget, Instant)>,
    saved: Option<(Instant, String, String)>,
}

impl Display {
    pub fn saved(&mut self, now: Instant, title: String, message: String) {
        self.saved = Some((now + Duration::from_secs(3), title, message));
    }
    fn observe(&mut self, values: Values, layout: &Layout, now: Instant) {
        self.until.retain(|(_, t)| *t > now);
        if self.saved.as_ref().is_some_and(|(t, _, _)| *t <= now) {
            self.saved = None;
        }
        let prev = self.previous.as_ref();
        for &widget in &layout.widgets {
            let d = &values.devices;
            let changed = match widget {
                Widget::Battery => {
                    values.low(layout.low).is_some()
                        && values.low(layout.low) != prev.and_then(|v| v.low(layout.low))
                }
                Widget::Profile => {
                    !d.profiles.is_empty() && prev.is_none_or(|v| v.devices.profiles != d.profiles)
                }
                Widget::Microphone => prev.map_or(
                    d.hardware_mic == Some(true) || d.audio_mic == Some(true),
                    |v| {
                        (d.hardware_mic.is_some() && d.hardware_mic != v.devices.hardware_mic)
                            || (d.audio_mic.is_some() && d.audio_mic != v.devices.audio_mic)
                    },
                ),
                Widget::ChatMix => {
                    d.chatmix.is_some() && prev.is_some_and(|v| v.devices.chatmix != d.chatmix)
                }
                Widget::Clips => values.clip.is_some_and(|(s, _, e)| {
                    (e.is_some() || matches!(s, Status::Saving | Status::Failed))
                        && prev
                            .and_then(|v| v.clip)
                            .is_none_or(|(old, _, err)| old != s || err != e)
                }),
            };
            if changed {
                self.until.retain(|(kind, _)| *kind != widget);
                self.until.push((widget, now + Duration::from_secs(3)));
            }
        }
        self.previous = Some(values);
    }

    pub fn panel(&mut self, layout: &Layout, values: Values, rows: &[Line], now: Instant) -> Panel {
        self.observe(values, layout, now);
        let mut panel = Panel::new(layout);
        let values = self.previous.as_ref().unwrap();
        for &widget in &layout.widgets {
            if layout.bar || self.until.iter().any(|(kind, _)| *kind == widget) {
                values.lines(widget, layout.low, &mut panel.lines);
            }
        }
        if layout.performance {
            panel.lines.extend_from_slice(rows);
        }
        if let Some((_, title, message)) = &self.saved {
            panel.lines.push(Line::new(title, message, GOOD));
        }
        panel
    }
}

pub(super) fn example(layout: &Layout) -> Panel {
    let now = Instant::now();
    let mut demo = Display::default();
    let mut settings = layout.clone();
    if !layout.bar && !layout.performance {
        // An event preview shows one actual notice at its real size.
        settings.widgets = layout
            .widgets
            .iter()
            .find(|&&w| w == Widget::ChatMix)
            .or_else(|| layout.widgets.first())
            .copied()
            .into_iter()
            .collect();
        settings.bar = true;
    }
    let values = Values {
        power: Some((
            "demo".into(),
            "Arctis Nova".into(),
            Battery {
                percent: 68,
                charging: Some(false),
            },
            false,
        )),
        devices: Snapshot {
            profiles: vec![("SteelNGine".into(), "FPS".into())],
            hardware_mic: Some(true),
            audio_mic: Some(false),
            chatmix: Some(chatmix::State {
                audio_enabled: true,
                source: chatmix::Source::Dial,
                balance: 30,
                game: 70,
                chat: 100,
            }),
            ..Default::default()
        },
        clip: Some((Status::Buffering, 30, None)),
    };
    demo.previous = Some(values.clone());
    let rows = if layout.performance {
        super::performance::example(layout)
    } else {
        Vec::new()
    };
    let mut panel = demo.panel(&settings, values, &rows, now);
    panel.title = t!("osd.sample");
    panel
}
