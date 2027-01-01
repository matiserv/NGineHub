//! Zgoda na animacje w urządzeniu, które zapisuje każdy kolor na stałe.
use std::rc::Rc;

use gpui::{App, Context, ParentElement, Styled};
use ngine_core::{
    device::{Origin, Settings, Storage, Topic},
    lights::{Canvas, wear},
    t, trace,
};

use super::{Lights, Panel};
use crate::{Inventory, RgbSupport, icons::Icon, widgets::*};

#[derive(Default)]
pub(super) struct Wear {
    /// Odczyt, z którego policzono dwa następne pola.
    seen: Option<Rc<Settings>>,
    canvas: Option<Canvas>,
    /// Urządzenie podaje swoje światła, więc da się je potem przywrócić.
    returns: bool,
    /// Pierwsze kliknięcie tylko pokazuje ostrzeżenie.
    asking: bool,
    /// Wybór już zapisany, którego nie potwierdził jeszcze następny skan.
    chosen: Option<bool>,
    failed: bool,
}

fn can_ask(lights: Option<&Lights>, has_canvas: bool, is_direct: bool) -> bool {
    match lights {
        None => has_canvas,
        // Silnik marki sam wysyła te światła i nie czyta zgody.
        Some(lights) if lights.still => is_direct,
        // Kolory na żywo już działają, a Studio wyklucza co innego niż pamięć.
        Some(_) => false,
    }
}

impl Panel {
    /// Liczone raz na odczyt, bo strona rysuje się wiele razy na sekundę.
    pub(super) fn find_canvas(&mut self) {
        let (Some(draft), Some(connection)) = (&self.draft, &self.device.connection) else {
            return;
        };
        let stored = &draft.stored;
        let seen = self.wear.seen.as_ref();
        if seen.is_some_and(|seen| Rc::ptr_eq(seen, stored)) {
            return;
        }
        let canvas = || Canvas::of(stored, connection.as_ref());
        self.wear.canvas = (!connection.paints_live()).then(canvas).flatten();
        self.wear.returns = stored.origin != Origin::Assumed
            && stored
                .not_reported
                .iter()
                .all(|setting| setting.topic() != Topic::Lighting);
        self.wear.seen = Some(stored.clone());
    }

    /// `None`, gdy nie ma o co pytać: program steruje światłami bez zapisów
    /// albo nie umie nimi sterować wcale.
    fn consent(&self, cx: &App) -> Option<bool> {
        let entry = self.integration?;
        let inventory = cx.try_global::<Inventory>()?;
        let grant = inventory.grants.get(&self.light.key);
        let is_allowed = grant.is_some_and(|grant| grant.allowed);
        let is_live = inventory.devices(self.device.kind).any(|report| {
            report.entry.id == entry.id
                && report.device.instance.as_ref() == Some(&self.device.instance)
                && report.device.shared_rgb
        });
        if is_live && !is_allowed {
            return None;
        }
        let is_direct = entry.rgb.is_some_and(RgbSupport::is_direct);
        let can_ask = can_ask(
            self.device.lights.as_ref(),
            self.wear.canvas.is_some(),
            is_direct,
        );
        (is_allowed || can_ask).then(|| self.wear.chosen.unwrap_or(is_allowed))
    }

    pub(super) fn wear_card(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let is_on = self.consent(cx)?;
        let storage = self.stored().map(|stored| stored.storage);
        let note = match (is_on, self.wear.returns) {
            (true, true) => t!("lights.wear.on"),
            (true, false) => t!("lights.wear.on_no_copy"),
            (false, _) if storage == Some(Storage::UntilReconnected) => t!("lights.wear.unsure"),
            (false, _) => t!("lights.wear.off"),
        };
        let can_change = is_on || (self.draft.is_some() && !self.busy());
        let page = card(t!("lights.wear")).child(switch_enabled(
            self.id("wear"),
            t!("lights.wear.switch"),
            note,
            is_on || self.wear.asking,
            can_change,
            cx,
            move |panel: &mut Self, cx| match is_on {
                true => panel.set_consent(false, cx),
                false => panel.wear.asking = !panel.wear.asking,
            },
        ));
        let page = page.children(self.wear.failed.then(|| warning(t!("lights.wear.error"))));
        if is_on || !self.wear.asking {
            return Some(page);
        }
        let no_copy = (!self.wear.returns).then(|| warning(t!("lights.wear.no_copy")));
        let yes = primary(
            self.id("wear-yes"),
            Icon::Check,
            t!("lights.wear.allow"),
            cx,
            |panel, cx| panel.set_consent(true, cx),
        );
        let no = button(
            self.id("wear-no"),
            t!("device.history.cancel"),
            true,
            cx,
            |panel, _| panel.wear.asking = false,
        );
        Some(
            page.child(warning(t!("lights.wear.warning")))
                .children(no_copy)
                .child(row().flex_wrap().gap_2().child(yes).child(no)),
        )
    }

    fn set_consent(&mut self, allowed: bool, cx: &mut Context<Self>) {
        let key = &self.light.key;
        let saved = match (&self.draft, allowed) {
            (Some(draft), true) => wear::allow(key, self.wear.canvas.clone(), &draft.stored),
            (None, true) => return,
            (_, false) => wear::refuse(key),
        };
        let address = crate::report::address(&self.device.instance, self.device.kind);
        let choice = if allowed { "allowed" } else { "refused" };
        match &saved {
            Ok(()) => trace::note("rgb", format_args!("{address} stored colours {choice}")),
            Err(error) => trace::error(
                "rgb",
                format_args!("{address} stored colours not {choice}: {error}"),
            ),
        }
        self.wear.asking = false;
        self.wear.failed = saved.is_err();
        if saved.is_ok() {
            self.wear.chosen = Some(allowed);
            // Skan dołącza urządzenie do Studia i wczytuje stronę od nowa.
            Inventory::refresh(cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{layout::Element, lights::Shape};

    #[test]
    fn the_question_appears_only_where_memory_is_the_obstacle() {
        let live = Lights::from(Shape::line(Element::Mouse, 1));
        let still = Lights {
            still: true,
            ..live.clone()
        };
        assert!(can_ask(None, true, false));
        assert!(!can_ask(None, false, true));
        assert!(can_ask(Some(&still), false, true));
        assert!(!can_ask(Some(&still), true, false));
        assert!(!can_ask(Some(&live), true, true));
    }
}
