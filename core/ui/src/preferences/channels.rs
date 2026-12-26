//! Zmiana kolejności jest korekcją wyjścia, wspólną dla wszystkich profili.
use super::*;
use ngine_core::lights::channels::{Order, Settings as ChannelSettings};

fn order_label(order: Order) -> gpui::Div {
    row()
        .gap_1()
        .children(order.label().chars().map(|channel| {
            let color = match channel {
                'R' => 0xff6767,
                'G' => 0x5ce8a4,
                _ => 0x73adff,
            };
            div().size(px(8.)).rounded_full().bg(rgb(color))
        }))
        .child(div().ml_1().child(order.label()))
}

impl Settings {
    pub(super) fn read_channels(&mut self) {
        self.channels = ChannelSettings::load().ok();
        self.notice = self.channels.is_none().then(|| t!("studio.channels_error"));
    }

    fn set_channels(&mut self, update: impl FnOnce(&mut ChannelSettings)) {
        // Wczytaj też wyjątki zmienione w niezależnie otwartym panelu marki.
        let Ok(mut next) = ChannelSettings::load() else {
            self.notice = Some(t!("studio.channels_error"));
            return;
        };
        update(&mut next);
        if next.save().is_err() {
            self.notice = Some(t!("hub.save_error"));
        } else {
            self.channels = Some(next);
            self.notice = None;
        }
    }

    pub(super) fn channel_panel(&self, cx: &mut Context<Self>) -> gpui::Div {
        let page = panel_page()
            .child(heading(t!("studio.order"), t!("studio.desc")))
            .when_some(self.notice, |page, text| page.child(warning(text)));
        let Some(settings) = self.channels else {
            return page;
        };
        let mut global = row().gap_2().flex_wrap();
        for order in Order::ALL {
            global = global.child(tile_content(
                format!("out-{}", order.label()),
                order_label(order),
                order == settings.global,
                cx,
                move |view, _| view.set_channels(|s| s.global = order),
            ));
        }
        let clear = button(
            "out-clear",
            t!("studio.reset_overrides"),
            Part::ALL
                .into_iter()
                .any(|part| settings.override_for(part).is_some()),
            cx,
            |view, _| view.set_channels(ChannelSettings::clear_overrides),
        );
        let mut rows = card_with(t!("studio.overrides"), clear);
        for part in Part::ALL {
            let custom = settings.override_for(part);
            let default = format!("{} · {}", t!("studio.inherit"), settings.global.label());
            let mut options = vec![default.clone().into()];
            options.extend(Order::ALL.map(|order| gpui::SharedString::from(order.label())));
            let pick = select(
                format!("out-{part:?}"),
                "",
                custom
                    .map(|order| order.label().to_owned())
                    .unwrap_or(default),
                options,
                self,
                cx,
                move |view, i, _| {
                    let order = i.checked_sub(1).and_then(|i| Order::ALL.get(i).copied());
                    view.set_channels(|s| s.set_override(part, order));
                },
            );
            rows = rows.child(
                row()
                    .gap_3()
                    .child(div().flex_1().min_w_0().child(part.label()))
                    .child(order_label(settings.order(part)))
                    .child(div().w(px(215.)).child(pick)),
            );
        }
        page.child(
            card(t!("studio.global"))
                .child(global)
                .child(hint(t!("studio.order_hint"))),
        )
        .child(rows)
    }
}
