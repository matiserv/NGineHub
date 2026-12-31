use super::Action;
use anyhow::Result;
use ngine_core::{
    badge::{self, Badge},
    t,
};
use std::borrow::Cow;
use tray_icon::{
    TrayIcon, TrayIconBuilder,
    menu::{Menu as NativeMenu, MenuItem, PredefinedMenuItem},
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Capture {
        recording: bool,
        paused: bool,
    },
    Badge {
        badge: Badge,
        connected: bool,
        muted: bool,
    },
    Battery {
        percent: u8,
        charging: bool,
        digits: bool,
    },
}

impl Icon {
    pub fn active(badge: Badge) -> Self {
        Self::Badge {
            badge,
            connected: true,
            muted: false,
        }
    }

    fn render(self) -> Result<tray_icon::Icon> {
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
        let pixels = match self {
            Self::Capture { recording, paused } => capture_pixels(size, recording, paused),
            Self::Badge {
                badge,
                connected,
                muted,
            } => badge.rgba(size, connected, muted),
            Self::Battery {
                percent,
                charging,
                digits,
            } => badge::battery(size, percent, charging, digits),
        };
        Ok(tray_icon::Icon::from_rgba(pixels, size, size)?)
    }
}

// Keep the capture indicator distinct from the main Hub and macro icons.
fn capture_pixels(size: u32, recording: bool, paused: bool) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((4 * size * size) as usize);
    let color = match (recording, paused) {
        (true, _) => [255, 78, 70],
        (_, true) => [242, 184, 75],
        _ => [165, 172, 185],
    };
    let unit = 16. / size as f32;
    for y in 0..size {
        for x in 0..size {
            let x = ((x as f32 + 0.5) * unit - 8.).abs();
            let y = ((y as f32 + 0.5) * unit - 8.).abs();
            let distance = x.hypot(y);
            let inside = if paused {
                (x - 2.).abs() < 1.2 && y < 3.5
            } else {
                distance < 3.7
            };
            pixels.extend_from_slice(if inside {
                &color
            } else if distance < 5.7 {
                &[26, 28, 32]
            } else {
                &[239, 241, 245]
            });
            pixels.push((((7.6 - distance) / unit + 0.5).clamp(0., 1.) * 255.) as u8);
        }
    }
    pixels
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Microphone {
    Device,
    Application,
    Clips,
}

#[derive(Clone, Copy)]
pub enum Menu {
    Hub,
    Moments { paused: bool },
    Profiles { settings: bool },
    Service { microphone: Option<Microphone> },
}

/// Only this component owns native tray handles. Coalescing identical
/// graphics avoids rasterizing the same SVG on every telemetry change.
pub struct Tray {
    icon: TrayIcon,
    image: Icon,
    mute: Option<(MenuItem, Microphone)>,
    capture_status: Option<MenuItem>,
}

impl Tray {
    pub fn new(id: &'static str, menu: Menu, title: &str, image: Icon) -> Result<Self> {
        let native = NativeMenu::new();
        let item = |action: Action, label: &str| {
            MenuItem::with_id(format!("{id}/{}", action.id()), label, true, None)
        };
        let mut mute = None;
        let mut capture_status = None;
        let (open, quit) = match menu {
            Menu::Moments { .. } => (
                t!("moments.title").to_owned(),
                t!("alerts.tray.quit").to_owned(),
            ),
            Menu::Hub => (
                t!("alerts.tray.open").to_owned(),
                t!("alerts.tray.quit").to_owned(),
            ),
            Menu::Profiles { .. } => (t!("profiles.open", title), t!("profiles.quit", title)),
            Menu::Service { .. } => (t!("service.open").to_owned(), t!("service.quit").to_owned()),
        };
        if let Menu::Moments { paused } = menu {
            let status = MenuItem::new(title, false, None);
            native.append(&status)?;
            capture_status = Some(status);
            let action = if paused {
                item(Action::Resume, t!("moments.resume"))
            } else {
                item(Action::Pause, t!("moments.pause"))
            };
            native.append(&action)?;
            let toggle = item(Action::ToggleMic, t!("moments.mute"));
            toggle.set_enabled(false);
            native.append(&toggle)?;
            mute = Some((toggle, Microphone::Clips));
        }
        native.append(&item(Action::Open, &open))?;
        if matches!(menu, Menu::Hub | Menu::Profiles { settings: true }) {
            native.append(&item(Action::Settings, t!("hub.settings")))?;
        }
        if let Menu::Profiles { .. } = menu {
            native.append(&item(Action::Pause, t!("profiles.pause")))?;
            native.append(&item(Action::Resume, t!("profiles.resume")))?;
        }
        if let Menu::Service {
            microphone: Some(source),
        } = menu
        {
            let toggle = item(Action::ToggleMic, t!("service.mute_mic"));
            toggle.set_enabled(false);
            native.append(&toggle)?;
            mute = Some((toggle, source));
        }
        native.append_items(&[&PredefinedMenuItem::separator(), &item(Action::Quit, &quit)])?;
        let icon = TrayIconBuilder::new()
            .with_id(id)
            .with_menu(Box::new(native))
            .with_menu_on_left_click(false)
            .with_icon(image.render()?)
            .with_tooltip(tooltip(title))
            .build()?;
        Ok(Self {
            icon,
            image,
            mute,
            capture_status,
        })
    }

    pub fn update(&mut self, title: &str, image: Icon) -> Result<()> {
        self.icon.set_tooltip(Some(tooltip(title)))?;
        if let Some(status) = &self.capture_status {
            status.set_text(title);
        }
        if image != self.image {
            self.icon.set_icon(Some(image.render()?))?;
            self.image = image;
        }
        Ok(())
    }

    pub fn microphone(&self, enabled: bool, muted: bool) {
        if let Some((toggle, source)) = &self.mute {
            toggle.set_enabled(enabled);
            toggle.set_text(match (muted, source) {
                (false, Microphone::Clips) => t!("moments.mute"),
                (true, Microphone::Clips) => t!("moments.unmute"),
                (false, _) => t!("service.mute_mic"),
                (true, Microphone::Device) => t!("service.unmute"),
                (true, Microphone::Application) => t!("service.unmute_app"),
            });
        }
    }
}

/// NOTIFYICONDATAW allows 127 UTF-16 units and the final NUL.
fn tooltip(text: &str) -> Cow<'_, str> {
    let text = if text.contains('\0') {
        Cow::Owned(text.replace('\0', ""))
    } else {
        Cow::Borrowed(text)
    };
    if text.encode_utf16().count() <= 127 {
        return text;
    }
    let mut used = 0;
    let mut truncated = text
        .chars()
        .take_while(|c| {
            used += c.len_utf16();
            used <= 126
        })
        .collect::<String>();
    truncated.push('…');
    Cow::Owned(truncated)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_indicator_distinguishes_waiting_recording_and_pause() {
        for size in [16, 20, 24, 32] {
            let idle = capture_pixels(size, false, false);
            let recording = capture_pixels(size, true, false);
            let paused = capture_pixels(size, false, true);
            assert_ne!(idle, recording);
            assert_ne!(recording, paused);
            assert_ne!(idle, paused);
            assert_eq!(recording.len(), (size * size * 4) as usize);
            assert_eq!(recording[3], 0);
        }
    }

    #[test]
    fn tooltips_fit_the_native_limit_without_splitting_surrogate_pairs() {
        let short = "A".repeat(127);
        assert!(matches!(tooltip(&short), Cow::Borrowed(_)));
        assert_eq!(tooltip("abc\0def"), "abcdef");
        let text = format!("{}{}", "a".repeat(125), "🎮".repeat(16));
        let tip = tooltip(&text);
        assert!(tip.ends_with('…'));
        assert_eq!(tip.encode_utf16().count(), 126);
    }
}
