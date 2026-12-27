//! Moduły kontrolera i jego ekrany. Interfejs dostaje wyłącznie migawkę
//! danych i natywny obraz wyjścia, bez widoku integracji.
use crate::{
    DeviceKind,
    device_panel::{self, Editor},
    selected_device,
    widgets::*,
};
use gpui::{
    App, Context, IntoElement, PathPromptOptions, Render, RenderImage, Window, img, prelude::*, px,
};
use image::RgbImage;
use ngine_core::{adapters::UsbInstance, t};
use std::{io, path::Path, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    Rgb,
    Clock,
    Photo,
}

#[derive(Clone, PartialEq)]
pub struct Settings {
    pub content: Content,
    pub brightness: u8,
    pub rotation: u8,
    pub photo: Option<Arc<RgbImage>>,
    pub revision: usize,
}

pub struct Modules {
    pub summary: String,
    pub modules: Vec<(String, usize)>,
    pub note: Option<&'static str>,
}

#[derive(Clone, Copy)]
pub struct Screen {
    /// Drugi element to klatka wyjścia tylko po zmianie wersji.
    pub load: fn(&str, Option<usize>) -> (Settings, Option<RgbImage>),
    pub save: fn(&str, Settings) -> io::Result<()>,
    pub import: fn(&Path) -> Option<Arc<RgbImage>>,
    pub note: &'static str,
    pub image_hint: &'static str,
    pub round: bool,
}

#[derive(Clone, Copy)]
pub struct Controller {
    pub cached: fn(&UsbInstance) -> Option<Result<Modules, String>>,
    pub probe: fn(&UsbInstance) -> Result<(), String>,
    pub note: &'static str,
}

#[derive(Clone, Copy)]
pub enum Feature {
    Controller(Controller),
    Screen(Screen),
}

pub struct Peripheral {
    pub usb: UsbInstance,
    pub name: &'static str,
    pub feature: Feature,
}

pub fn editors(
    id: &'static str,
    title: &'static str,
    devices: Vec<Peripheral>,
    cx: &mut App,
) -> Vec<Editor> {
    let selected = selected_device(cx);
    let devices: Vec<_> = devices
        .into_iter()
        .filter(|d| selected.is_none_or(|id| id == d.usb.id))
        .collect();
    if devices.is_empty() {
        return Vec::new();
    }
    let view = cx.new(|cx| {
        Cards(
            devices
                .into_iter()
                .map(|device| {
                    cx.new(|_| Panel {
                        device,
                        busy: false,
                        error: None,
                        preview: None,
                        saved: false,
                    })
                })
                .collect(),
        )
    });
    vec![Editor {
        id,
        title,
        icon: Icon::Screen,
        kinds: &[DeviceKind::Strip],
        joins: None,
        group: None,
        view: crate::panel::PanelView::new(view),
    }]
}

struct Cards(Vec<gpui::Entity<Panel>>);
impl Render for Cards {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = selected_device(cx);
        column().gap_3().children(
            self.0
                .iter()
                .filter(|panel| Some(panel.read(cx).device.usb.id.as_str()) == selected)
                .cloned(),
        )
    }
}

struct Panel {
    device: Peripheral,
    busy: bool,
    saved: bool,
    error: Option<String>,
    preview: Option<(usize, Arc<RenderImage>)>,
}

impl Panel {
    fn can_start(&self, cx: &App) -> bool {
        !self.busy && selected_device(cx) == Some(self.device.usb.id.as_str())
    }
    fn read(&mut self, cx: &mut Context<Self>) {
        let Feature::Controller(controller) = self.device.feature else {
            return;
        };
        if !self.can_start(cx) {
            return;
        }
        self.busy = true;
        self.error = None;
        let usb = self.device.usb.clone();
        cx.spawn(async move |panel, cx| {
            let result = cx
                .background_spawn(async move { (controller.probe)(&usb) })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.busy = false;
                panel.error = result.err();
                if panel.can_start(cx) {
                    device_panel::reload(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn hub(&self, controller: Controller, cx: &mut Context<Self>) -> gpui::Div {
        let label = if self.busy {
            t!("corsair.link.probing")
        } else {
            t!("corsair.link.probe")
        };
        let title = self.title();
        let mut group = card_with(
            title,
            button("link-read", label, !self.busy, cx, Self::read),
        )
        .child(hint(controller.note));
        match (controller.cached)(&self.device.usb) {
            Some(Ok(layout)) => {
                group = group.child(card_title(layout.summary));
                for (label, leds) in layout.modules {
                    group = group.child(
                        row()
                            .justify_between()
                            .child(label)
                            .child(hint(format!("{leds} LED"))),
                    );
                }
                if let Some(note) = layout.note {
                    group = group.child(hint(note));
                }
            }
            Some(Err(error)) if self.error.is_none() => {
                group = group.child(warning(error));
            }
            _ => {}
        }
        group
    }

    fn title(&self) -> String {
        let suffix: String = self.device.usb.id.chars().take(6).collect();
        format!("{} · {suffix}", self.device.name)
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        let Feature::Screen(screen) = self.device.feature else {
            return;
        };
        if !self.can_start(cx) {
            return;
        }
        let id = self.device.usb.id.clone();
        let (before, _) = (screen.load)(&id, self.preview.as_ref().map(|(revision, _)| *revision));
        let mut settings = before.clone();
        change(&mut settings);
        if settings == before {
            return;
        }
        self.busy = true;
        self.saved = false;
        self.error = None;
        cx.spawn(async move |panel, cx| {
            let result = cx
                .background_spawn(async move { (screen.save)(&id, settings) })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.busy = false;
                panel.saved = result.is_ok();
                panel.error = result.err().map(|_| t!("corsair.link.save_error").into());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn choose(&mut self, cx: &mut Context<Self>) {
        let Feature::Screen(screen) = self.device.feature else {
            return;
        };
        if !self.can_start(cx) {
            return;
        }
        self.saved = false;
        self.busy = true;
        self.error = None;
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |panel, cx| {
            let result = if let Ok(Ok(Some(paths))) = answer.await
                && let Some(path) = paths.into_iter().next()
            {
                Some(
                    cx.background_spawn(async move { (screen.import)(&path) })
                        .await,
                )
            } else {
                None
            };
            let _ = panel.update(cx, |panel, cx| {
                panel.busy = false;
                match result {
                    Some(Some(photo)) => panel.change(cx, |settings| {
                        settings.photo = Some(photo);
                        settings.content = Content::Photo;
                    }),
                    Some(None) => panel.error = Some(t!("corsair.link.image_error").into()),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn screen(&mut self, screen: Screen, cx: &mut Context<Self>) -> gpui::Div {
        let (settings, frame) = (screen.load)(
            &self.device.usb.id,
            self.preview.as_ref().map(|(rev, _)| *rev),
        );
        if let Some(pixels) = frame {
            let bgra = image::RgbaImage::from_fn(pixels.width(), pixels.height(), |x, y| {
                let [r, g, b] = pixels.get_pixel(x, y).0;
                image::Rgba([b, g, r, 255])
            });
            self.preview = Some((
                settings.revision,
                Arc::new(RenderImage::new(vec![image::Frame::new(bgra)])),
            ));
        }
        let photo = settings.photo.is_some();
        let mut modes = vec![
            (Content::Rgb, t!("corsair.link.rgb")),
            (Content::Clock, t!("corsair.link.clock")),
        ];
        if photo {
            modes.push((Content::Photo, t!("corsair.link.photo")));
        }
        let controls = column()
            .when(self.busy, |v| v.opacity(0.55))
            .gap_2()
            .flex_1()
            .min_w_0()
            .child(choices(
                "lcd-content",
                settings.content,
                &modes,
                cx,
                |panel, mode, cx| panel.change(cx, |s| s.content = mode),
            ))
            .child(hint(t!("corsair.link.rotation")))
            .child(choices(
                "lcd-turn",
                settings.rotation,
                &[(0, "0°"), (1, "90°"), (2, "180°"), (3, "270°")],
                cx,
                |panel, angle, cx| panel.change(cx, |s| s.rotation = angle),
            ))
            .child(hint(t!("corsair.link.brightness")))
            .child(choices(
                "lcd-light",
                settings.brightness,
                &[
                    (10, "10%"),
                    (25, "25%"),
                    (50, "50%"),
                    (75, "75%"),
                    (100, "100%"),
                ],
                cx,
                |panel, brightness, cx| panel.change(cx, |s| s.brightness = brightness),
            ));
        let preview = column()
            .items_center()
            .gap_2()
            .children(
                self.preview
                    .as_ref()
                    .filter(|(rev, _)| *rev == settings.revision)
                    .map(|(_, image)| {
                        img(image.clone())
                            .size(px(148.))
                            .when(screen.round, |v| v.rounded_full())
                            .flex_none()
                    }),
            )
            .child(hint(t!("extras.preview")));
        let mut files = row().gap_2().flex_wrap().child(button_with(
            "link-image",
            Icon::Image,
            t!("corsair.link.file"),
            !self.busy,
            cx,
            Self::choose,
        ));
        if photo {
            files = files.child(button(
                "link-remove",
                t!("corsair.link.remove"),
                !self.busy,
                cx,
                |panel, cx| {
                    panel.change(cx, |s| {
                        s.photo = None;
                        if s.content == Content::Photo {
                            s.content = Content::Rgb;
                        }
                    })
                },
            ));
        }

        card(self.title())
            .child(hint(screen.note))
            .child(row().gap_4().flex_wrap().child(preview).child(controls))
            .child(files)
            .child(hint(screen.image_hint))
            .when(self.saved, |v| v.child(hint(t!("extras.local_saved"))))
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = match self.device.feature {
            Feature::Screen(screen) => self.screen(screen, cx),
            Feature::Controller(controller) => self.hub(controller, cx),
        };
        view.children(self.error.clone().map(warning))
    }
}
