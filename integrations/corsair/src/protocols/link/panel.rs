//! Karta LINK. Rysowanie i montowanie nie wykonują operacji HID.

use super::{
    HUB, UsbInstance, XD5_LCD, cached, is_lcd,
    lcd::{self, Content, Settings},
    probe, rival,
};
use crate::catalog::CORSAIR;
use gpui::{
    App, Context, IntoElement, PathPromptOptions, Render, RenderImage, Window, img, prelude::*, px,
};
use ngine_core::{adapters::HardwareSnapshot, config::Rgb, t};
use ngine_ui::{
    DeviceKind,
    device_panel::{self, Editor},
    selected_device,
    widgets::*,
};
use std::sync::Arc;

pub fn editors(cx: &mut App) -> Vec<Editor> {
    let selected = selected_device(cx);
    let devices: Vec<_> = HardwareSnapshot::default()
        .usb()
        .iter()
        .filter(|usb| usb.vid == CORSAIR && (usb.pid == HUB || is_lcd(usb.pid)))
        .filter(|usb| selected.is_none_or(|id| id == usb.id))
        .cloned()
        .collect();
    if devices.is_empty() {
        return vec![];
    }
    let view = cx.new(|cx| {
        let views = devices
            .into_iter()
            .map(|usb| {
                cx.new(|_| Panel {
                    usb,
                    busy: false,
                    error: None,
                    preview: None,
                })
            })
            .collect();
        Cards(views)
    });
    vec![Editor {
        id: "icue-link",
        title: "LINK",
        icon: Icon::Screen,
        kinds: &[DeviceKind::Strip],
        joins: None,
        view: view.into(),
    }]
}

struct Cards(Vec<gpui::Entity<Panel>>);

impl Render for Cards {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        column().gap_3().children(self.0.iter().cloned())
    }
}

struct Panel {
    usb: UsbInstance,
    busy: bool,
    error: Option<String>,
    preview: Option<(usize, Arc<RenderImage>)>,
}

impl Panel {
    fn read(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        let usb = self.usb.clone();
        cx.spawn(async move |panel, cx| {
            let result = cx
                .background_spawn(async move {
                    if rival() {
                        return Err(t!("corsair.link.conflict").to_owned());
                    }
                    probe(&usb).map_err(|error| error.message())
                })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.busy = false;
                panel.error = result.err();
                device_panel::reload(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn hub(&self, cx: &mut Context<Self>) -> gpui::Div {
        let label = if self.busy {
            t!("corsair.link.probing")
        } else {
            t!("corsair.link.probe")
        };
        let title = format!("iCUE LINK System Hub · {}", self.suffix());
        let mut group = card_with(
            title,
            button("link-read", label, !self.busy, cx, Self::read),
        )
        .child(hint(t!("corsair.link.probe_hint")));
        match cached(&self.usb) {
            Some(Ok(layout)) => {
                group = group.child(card_title(layout.summary()));
                for module in &layout.modules {
                    group = group.child(
                        row()
                            .justify_between()
                            .child(module.label())
                            .child(hint(format!("{} LED", module.visible))),
                    );
                }
                if layout.hidden() {
                    group = group.child(hint(t!("corsair.link.hidden")));
                }
            }
            Some(Err(error)) if self.error.is_none() => {
                group = group.child(hint(error.message()));
            }
            _ => {}
        }
        group
    }

    fn suffix(&self) -> String {
        self.usb.id.chars().take(6).collect()
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let id = self.usb.id.clone();
        let mut settings = Settings::get(&id);
        change(&mut settings);
        cx.spawn(async move |panel, cx| {
            let result = cx.background_spawn(async move { settings.save(&id) }).await;
            let _ = panel.update(cx, |panel, cx| {
                panel.busy = false;
                panel.error = result.err().map(|_| t!("corsair.link.save_error").into());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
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
                    cx.background_spawn(async move { Settings::import(&path) })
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

    fn preview(&mut self, settings: &Settings) -> Arc<RenderImage> {
        if let Some((revision, image)) = &self.preview
            && *revision == settings.revision
        {
            return image.clone();
        }
        let colors = std::array::from_fn::<_, 24, _>(|index| {
            let n = 20 * index.min(24 - index) as u8;
            Rgb(255 - n, 152, 15 + n)
        });
        let pixels = lcd::render(settings, &colors, (12, 34));
        let bgra = image::RgbaImage::from_fn(pixels.width(), pixels.height(), |x, y| {
            let [r, g, b] = pixels.get_pixel(x, y).0;
            image::Rgba([b, g, r, 255])
        });
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(bgra)]));
        self.preview = Some((settings.revision, image.clone()));
        image
    }

    fn screen(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let settings = Settings::get(&self.usb.id);
        let photo = settings.photo.is_some();
        let mut modes = vec![
            (Content::Rgb, t!("corsair.link.rgb")),
            (Content::Clock, t!("corsair.link.clock")),
        ];
        if photo {
            modes.push((Content::Photo, t!("corsair.link.photo")));
        }
        let controls = column()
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
        let preview = img(self.preview(&settings))
            .size(px(148.))
            .rounded_full()
            .flex_none();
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
        let name = if self.usb.pid == XD5_LCD {
            "iCUE LINK XD5 LCD"
        } else {
            "iCUE LINK LCD"
        };
        card(format!("{name} · {}", self.suffix()))
            .child(hint(t!("corsair.link.lcd")))
            .child(row().gap_4().flex_wrap().child(preview).child(controls))
            .child(files)
            .child(hint(t!("corsair.link.image_hint")))
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = if is_lcd(self.usb.pid) {
            self.screen(cx)
        } else {
            self.hub(cx)
        };
        view.children(
            self.error
                .clone()
                .map(|text| hint(text).text_color(gpui::rgb(WARNING))),
        )
    }
}
