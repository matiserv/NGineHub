//! Pasek nad stroną urządzeń. Pojawia się tylko wtedy, gdy światła czegoś
//! wymagają: zgody na pobranie, ponownej próby albo włączenia serwera SDK.
use super::Family;
use crate::{
    DeviceKind, Integration, Inventory, OpenRgbPackage,
    openrgb::{Changed, Link},
    sync::Services,
    widgets::*,
};
use gpui::{AnyView, Context, IntoElement, Render, Window, div, prelude::*};
use ngine_core::t;

pub(super) struct Page {
    integration: &'static Integration,
    family: Family,
    kind: Option<DeviceKind>,
    instance: Option<String>,
    devices: AnyView,
}

/// Co pokazać. Osobno od rysowania, żeby dało się sprawdzić każdy stan.
#[derive(Debug, PartialEq, Eq)]
enum Notice {
    Nothing,
    Install { failed: bool },
    Installing,
    Connecting,
    Retrying,
    Failed,
    Unreachable,
    NoMatch,
    Access,
}

fn notice(link: Link, package: OpenRgbPackage) -> Notice {
    match link {
        Link::Idle | Link::Ready => Notice::Nothing,
        Link::Package => match package {
            OpenRgbPackage::Preparing => Notice::Installing,
            OpenRgbPackage::Failed => Notice::Install { failed: true },
            OpenRgbPackage::Missing => Notice::Install { failed: false },
            // Pakiet właśnie doszedł, a sesja zaraz ruszy.
            OpenRgbPackage::Checking | OpenRgbPackage::Ready => Notice::Connecting,
        },
        Link::Connecting => Notice::Connecting,
        Link::Retrying => Notice::Retrying,
        Link::Failed => Notice::Failed,
        Link::Unreachable => Notice::Unreachable,
        Link::Access => Notice::Access,
        Link::NoMatch => Notice::NoMatch,
    }
}

impl Page {
    pub fn new(
        integration: &'static Integration,
        family: Family,
        kind: Option<DeviceKind>,
        instance: Option<String>,
        devices: AnyView,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_global::<Changed>(|_, cx| cx.notify()).detach();
        cx.observe_global::<OpenRgbPackage>(|_, cx| cx.notify())
            .detach();
        Self {
            integration,
            family,
            kind,
            instance,
            devices,
        }
    }

    /// Strona klawiatury z własnym protokołem nie powinna mówić o OpenRGB.
    fn needs_openrgb(&self, cx: &Context<Self>) -> bool {
        let Some(inventory) = cx.try_global::<Inventory>() else {
            return false;
        };
        inventory.lighting().any(|report| {
            report.entry.id == self.integration.id
                && report.device.shared_rgb
                && self.kind.is_none_or(|kind| kind == report.device.kind)
                && (self.instance.is_none() || self.instance == report.device.instance)
        })
    }

    fn strip(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let line = row().gap_3().flex_wrap().px_6().pt_4();
        let text = |note: gpui::Div| div().min_w_0().flex_1().child(note);
        let usb = self.family == Family::RgbNgine;
        if usb && !ngine_core::openrgb::usb::enabled() {
            return Some(line.child(text(hint(t!("rgbngine.disabled")))));
        }
        if !usb && !self.needs_openrgb(cx) {
            return None;
        }
        let sessions = &cx.try_global::<Services>()?.sessions;
        let link = sessions.link(self.family);
        let mut state = notice(link, OpenRgbPackage::current(cx));
        if usb
            && link.connected()
            && let Some(roster) = sessions.roster(self.family)
        {
            let mut targets = roster
                .devices
                .iter()
                .filter(|d| {
                    self.kind.is_none_or(|kind| kind.art() == d.part)
                        && (self.instance.is_none() || self.instance == d.instance)
                })
                .peekable();
            if targets.peek().is_none()
                || !cx
                    .try_global::<Inventory>()
                    .is_some_and(|i| i.has_brand(self.integration.id))
            {
                state = Notice::NoMatch;
            } else if targets.all(|d| !d.paintable && !d.has_effects) {
                return Some(line.child(text(hint(t!("lights.onboard_only")))));
            }
        }
        Some(match state {
            Notice::Nothing => return None,
            Notice::Installing => line.child(text(hint(t!("hub.devices.preparing")))),
            Notice::Connecting => line.child(text(hint(t!("hub.rgb.connecting")))),
            Notice::Retrying => line.child(text(hint(t!("hub.rgb.retrying")))),
            Notice::Unreachable => line.child(text(warning(t!("hub.rgb.own_silent")))),
            Notice::Install { .. } if !ngine_platform::CAPABILITIES.bundled_openrgb => {
                line.child(text(hint(t!("hub.linux.openrgb"))))
            }
            Notice::Install { failed } => line
                .child(text(if failed {
                    warning(t!("hub.rgb.package"))
                } else {
                    hint(t!("hub.rgb.download"))
                }))
                .child(primary(
                    "install-openrgb",
                    Icon::Refresh,
                    t!("hub.devices.prepare"),
                    cx,
                    |_, cx| OpenRgbPackage::prepare(cx),
                )),
            why @ (Notice::Failed | Notice::Access | Notice::NoMatch) => line
                .child(text(warning(match why {
                    Notice::Access => t!("rgbngine.access"),
                    Notice::NoMatch if usb && link.connected() => t!("rgbngine.missing"),
                    Notice::NoMatch => t!("rgbngine.mismatch"),
                    _ => t!("hub.rgb.offline"),
                })))
                .child(button_with(
                    "retry-openrgb",
                    Icon::Refresh,
                    t!("hub.rgb.retry"),
                    true,
                    cx,
                    |page, cx| cx.global::<Services>().sessions.retry(page.family),
                )),
        })
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        column()
            .size_full()
            .children(self.strip(cx))
            .child(div().flex_1().min_h_0().child(self.devices.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_package_offers_one_action_and_then_connects_by_itself() {
        use OpenRgbPackage::*;
        let missing = |package| notice(Link::Package, package);
        assert_eq!(missing(Missing), Notice::Install { failed: false });
        assert_eq!(missing(Preparing), Notice::Installing);
        assert_eq!(missing(Failed), Notice::Install { failed: true });
        assert_eq!(missing(Ready), Notice::Connecting);
    }

    #[test]
    fn a_working_session_needs_no_explanation_unless_it_belongs_to_the_user() {
        let ready = OpenRgbPackage::Ready;
        assert_eq!(notice(Link::Ready, ready), Notice::Nothing);
        assert_eq!(notice(Link::Idle, OpenRgbPackage::Missing), Notice::Nothing);
        assert_eq!(notice(Link::Unreachable, ready), Notice::Unreachable);
        assert_eq!(notice(Link::Failed, ready), Notice::Failed);
        assert_eq!(notice(Link::Access, ready), Notice::Access);
        assert_eq!(notice(Link::NoMatch, ready), Notice::NoMatch);
    }
}
