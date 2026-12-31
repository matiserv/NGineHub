//! Hub-only phone pairing. No listener is started by viewing this tab.
use super::*;
use crate::mobile::Bridge;
use ngine_core::mobile::{self, Access};
use std::{net::Ipv4Addr, sync::Arc, time::Instant};

#[derive(Default)]
pub(super) struct Editor {
    addresses: Vec<Ipv4Addr>,
    selected: Option<Ipv4Addr>,
    edit: Option<String>,
    access: Access,
    qr: Option<(String, Arc<gpui::RenderImage>)>,
    poll: Option<gpui::Task<()>>,
}
fn hub(cx: &App) -> Option<&mobile::Server> {
    cx.try_global::<Bridge>()?.server.as_ref()
}
fn image(data: &str) -> Option<Arc<gpui::RenderImage>> {
    let code = mobile::qr(data)?;
    let size = code.width() * (540 / code.width()).max(1);
    let gray = image::imageops::resize(&code, size, size, image::imageops::Nearest);
    let rgba = image::DynamicImage::ImageLuma8(gray).into_rgba8();
    Some(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
        rgba,
    )])))
}

impl Settings {
    pub(super) fn close_phones(&mut self, cx: &mut Context<Self>) {
        if let Some(server) = hub(cx) {
            server.cancel();
        }
        self.clear_code(cx);
        self.phone = Editor::default();
    }
    pub(super) fn open_phones(&mut self, cx: &mut Context<Self>) {
        self.phone.addresses = mobile::addresses();
        if let Some(inv) = hub(cx).and_then(|s| s.invitation()) {
            self.phone.qr = image(&inv.qr).map(|img| (inv.qr, img));
        }
        self.phone.selected =
            hub(cx)
                .map(|s| *s.address().ip())
                .or(match self.phone.addresses.as_slice() {
                    [ip] => Some(*ip),
                    _ => None,
                });
        self.phone.poll = Some(cx.spawn(async move |view, cx| {
            let mut was_busy = false;
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if !view
                    .update(cx, |v, cx| {
                        if v.tab != Tab::Phones {
                            return false;
                        }
                        let invite = hub(cx).and_then(|s| s.invitation());
                        if invite.is_none() && v.phone.qr.is_some() {
                            v.clear_code(cx);
                        }
                        let busy = invite.is_some() || hub(cx).and_then(|s| s.pending()).is_some();
                        if busy || was_busy {
                            was_busy = busy;
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        }));
    }
    fn clear_code(&mut self, cx: &mut Context<Self>) {
        if let Some((_, img)) = self.phone.qr.take() {
            cx.drop_image(img, None);
        }
        cx.notify();
    }
    fn phone_action(
        &mut self,
        cx: &mut Context<Self>,
        apply: impl FnOnce(&mobile::Server) -> std::io::Result<()>,
    ) {
        self.notice = if hub(cx).is_some_and(|s| apply(s).is_ok()) {
            None
        } else {
            Some(t!("mobile.failed"))
        };
        self.phone.edit = None;
        self.phone.access = Access::default();
        self.clear_code(cx);
    }
    pub(super) fn phones(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut page = panel_page().child(heading(t!("mobile.title"), t!("mobile.intro")));
        let Some(server) = hub(cx) else {
            let mut list = row().flex_wrap().gap_2();
            for &ip in &self.phone.addresses {
                list = list.child(tile(
                    format!("phone-{ip}"),
                    ip.to_string(),
                    self.phone.selected == Some(ip),
                    cx,
                    move |v, _| v.phone.selected = Some(ip),
                ));
            }
            let mut settings = card("NgineApp").child(hint(t!("mobile.lan"))).child(list);
            if cx.try_global::<Bridge>().is_some_and(|b| b.failed) {
                settings = settings.child(warning(t!("mobile.failed"))).child(button(
                    "phone-stop-old",
                    t!("mobile.stop"),
                    true,
                    cx,
                    |v, cx| {
                        v.notice = crate::mobile::switch(None, cx)
                            .err()
                            .map(|_| t!("mobile.failed"))
                    },
                ));
            }
            let start = self.phone.selected.is_some() && cx.has_global::<Bridge>();
            return page.child(
                settings.child(
                    row()
                        .gap_2()
                        .flex_wrap()
                        .child(button(
                            "phone-on",
                            t!("mobile.start"),
                            start,
                            cx,
                            |v, cx| {
                                v.notice = crate::mobile::switch(v.phone.selected, cx)
                                    .err()
                                    .map(|_| t!("mobile.failed"));
                            },
                        ))
                        .child(button(
                            "phone-list",
                            t!("mobile.refresh"),
                            true,
                            cx,
                            Self::open_phones,
                        )),
                ),
            );
        };
        let address = server.address();
        let fingerprint = server.fingerprint().to_owned();
        let invitation = server.invitation();
        let pending = server.pending();
        let phones = server.phones();
        let mut main = card_with(
            format!("{} · {address}", t!("mobile.ip")),
            button("phone-off", t!("mobile.stop"), true, cx, |v, cx| {
                v.notice = crate::mobile::switch(None, cx)
                    .err()
                    .map(|_| t!("mobile.failed"));
                v.phone.edit = None;
                v.clear_code(cx);
            }),
        )
        .child(hint(format!(
            "SHA-256 · {}",
            fingerprint
                .as_bytes()
                .chunks(8)
                .map(|chunk| String::from_utf8_lossy(chunk))
                .collect::<Vec<_>>()
                .join(" ")
        )));
        if let Some(p) = pending {
            let ticket = p.ticket;
            let approve = ticket.clone();
            main = main.child(divider()).child(
                card(format!("{} · {}", p.name, p.code))
                    .child(hint(t!("mobile.compare")))
                    .child(self.grants(cx))
                    .child(
                        row()
                            .gap_2()
                            .flex_wrap()
                            .child(button(
                                "phone-approve",
                                t!("mobile.approve"),
                                true,
                                cx,
                                move |v, cx| {
                                    let access = v.phone.access.clone();
                                    v.phone_action(cx, |s| s.confirm(&approve, access).map(|_| ()));
                                },
                            ))
                            .child(button(
                                "phone-deny",
                                t!("mobile.reject"),
                                true,
                                cx,
                                move |v, cx| {
                                    v.phone_action(cx, |s| {
                                        if s.pending().is_some_and(|p| p.ticket == ticket) {
                                            s.cancel();
                                        }
                                        Ok(())
                                    })
                                },
                            )),
                    ),
            );
        } else if let Some(inv) = invitation {
            if let Some((_, img)) = self.phone.qr.as_ref().filter(|(s, _)| *s == inv.qr) {
                main = main.child(gpui::img(img.clone()).w(px(254.)).h(px(254.)).flex_none());
            }
            let seconds = inv
                .expires
                .saturating_duration_since(Instant::now())
                .as_secs();
            main = main
                .child(hint(t!("mobile.scan")))
                .child(card_title(format!(
                    "{}   ·   {}  {} s",
                    inv.manual,
                    t!("mobile.valid"),
                    seconds
                )))
                .child(button(
                    "phone-cancel",
                    t!("profiles.cancel"),
                    true,
                    cx,
                    |v, cx| {
                        v.phone_action(cx, |s| {
                            s.cancel();
                            Ok(())
                        })
                    },
                ));
        } else {
            main = main.child(button(
                "phone-add",
                t!("mobile.invite"),
                true,
                cx,
                |v, cx| {
                    v.clear_code(cx);
                    v.phone.edit = None;
                    v.phone.access = Access::default();
                    if let Some(inv) = hub(cx).and_then(|s| s.invite().ok()) {
                        v.phone.qr = image(&inv.qr).map(|img| (inv.qr, img));
                        v.notice = None;
                    } else {
                        v.notice = Some(t!("mobile.failed"))
                    }
                },
            ));
        }
        page = page.child(main);
        let busy = hub(cx).is_some_and(|s| s.pending().is_some() || s.invitation().is_some());
        for p in phones {
            let id = p.id;
            let revoke = id.clone();
            let mut section = card_with(
                p.name,
                button(
                    format!("phone-revoke-{id}"),
                    t!("mobile.revoke"),
                    true,
                    cx,
                    move |v, cx| {
                        v.phone_action(cx, |s| s.revoke(&revoke));
                        if v.notice.is_none() {
                            crate::mobile::cancel_preview(Some(&revoke), cx);
                        }
                    },
                ),
            );
            if !busy && self.phone.edit.as_ref() == Some(&id) {
                section = section.child(self.grants(cx)).child(
                    row()
                        .flex_wrap()
                        .gap_2()
                        .child(button(
                            "phone-save",
                            t!("mobile.apply"),
                            true,
                            cx,
                            move |v, cx| {
                                let a = v.phone.access.clone();
                                v.phone_action(cx, |s| s.set_access(&id, a));
                                if v.notice.is_none() {
                                    crate::mobile::cancel_preview(Some(&id), cx);
                                }
                            },
                        ))
                        .child(button(
                            "phone-close",
                            t!("profiles.cancel"),
                            true,
                            cx,
                            |v, _| v.phone.edit = None,
                        )),
                );
            } else {
                section = section.child(button(
                    format!("phone-edit-{id}"),
                    t!("mobile.permissions"),
                    !busy,
                    cx,
                    move |v, _| {
                        v.phone.edit = Some(id.clone());
                        v.phone.access = p.access.clone();
                    },
                ));
            }
            page = page.child(section);
        }
        page
    }
    fn grants(&self, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.phone.access;
        let mut list = row().flex_wrap().gap_2();
        for (i, (name, on)) in [
            (t!("mobile.control"), a.control),
            (t!("mobile.profiles"), a.profiles),
            (t!("mobile.hardware"), a.hardware),
            (t!("mobile.hub"), a.hub),
            (t!("mobile.clips"), a.clips),
            (t!("mobile.reports"), a.reports),
        ]
        .into_iter()
        .enumerate()
        {
            list = list.child(tile(format!("access-{i}"), name, on, cx, move |v, _| {
                let a = &mut v.phone.access;
                let b = match i {
                    0 => &mut a.control,
                    1 => &mut a.profiles,
                    2 => &mut a.hardware,
                    3 => &mut a.hub,
                    4 => &mut a.clips,
                    _ => &mut a.reports,
                };
                *b = !*b;
            }));
        }
        let mut devices = row().flex_wrap().gap_2().child(tile(
            "access-all",
            t!("mobile.all"),
            a.devices.is_empty(),
            cx,
            |v, _| v.phone.access.devices.clear(),
        ));
        for (id, name) in crate::mobile::candidates(cx) {
            devices = devices.child(tile(
                format!("grant-{id}"),
                name,
                a.devices.contains(&id),
                cx,
                move |v, _| {
                    let d = &mut v.phone.access.devices;
                    if !d.contains(&id) {
                        d.push(id.clone())
                    } else if d.len() > 1 {
                        d.retain(|i| i != &id)
                    }
                },
            ));
        }
        column()
            .gap_3()
            .child(hint(t!("mobile.read")))
            .child(list)
            .child(devices)
    }
}
