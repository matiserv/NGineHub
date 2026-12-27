//! A read-only gauge for the latest confirmed measurement. Missing values
//! never become empty batteries, and charging is only shown when reported.
use super::*;
use ngine_core::device::Battery;

const INNER: f32 = 18.;

#[derive(Clone, Copy)]
struct Gauge {
    percent: u8,
    charging: bool,
}

impl Gauge {
    fn reading(battery: Option<Battery>) -> Option<Self> {
        let battery = battery.filter(|b| b.percent <= 100)?;
        Some(Self {
            percent: battery.percent,
            charging: battery.charging == Some(true),
        })
    }

    fn color(self) -> u32 {
        match self.percent {
            _ if self.charging => GOOD,
            0..=10 => DANGER,
            11..=20 => WARNING,
            _ => TEXT,
        }
    }

    fn fill(self) -> f32 {
        if self.percent == 0 {
            0.
        } else {
            // Reserve at least one visible pixel for a non-empty battery.
            (INNER * f32::from(self.percent) / 100.).max(1.)
        }
    }

    fn view(self, scale: f32) -> gpui::Div {
        let color = self.color();
        let unit = |n: f32| px(n * scale);
        let body = div()
            .flex_none()
            .w(unit(INNER + 4.))
            .h(unit(12.))
            .rounded(unit(3.))
            .border(unit(1.))
            .border_color(rgb(if color == TEXT { TEXT_DIM } else { color }))
            .p(unit(1.))
            .when(self.percent > 0, |v| {
                v.child(
                    div()
                        .h_full()
                        .w(unit(self.fill()))
                        .rounded(unit(1.))
                        .bg(rgb(color)),
                )
            });
        let gauge = row().flex_none().gap(unit(1.)).child(body).child(
            div()
                .w(unit(2.))
                .h(unit(6.))
                .rounded(unit(1.))
                .bg(rgb(TEXT_DIM)),
        );
        row()
            .flex_none()
            .gap(unit(4.))
            .child(gauge)
            .when(self.charging, |v| {
                v.child(icon(Icon::Bolt, 13. * scale, color))
            })
            .child(
                hint(format!("{}%", self.percent))
                    .text_color(rgb(color))
                    .font_weight(FontWeight::MEDIUM)
                    .when(scale > 1., |label| {
                        label
                            .font_family(DISPLAY)
                            .text_size(unit(12.))
                            .line_height(unit(14.))
                    }),
            )
    }
}

pub(crate) fn battery_indicator(battery: Option<Battery>) -> Option<gpui::Div> {
    Gauge::reading(battery).map(|g| g.view(1.))
}

pub(crate) fn large_battery(battery: Battery) -> Option<gpui::Div> {
    Gauge::reading(Some(battery)).map(|g| g.view(3.))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gauge(percent: u8, charging: Option<bool>) -> Gauge {
        Gauge::reading(Some(Battery { percent, charging })).unwrap()
    }

    #[test]
    fn missing_and_invalid_levels_are_hidden_but_zero_is_real() {
        assert!(Gauge::reading(None).is_none());
        for percent in [101, 255] {
            assert!(
                Gauge::reading(Some(Battery {
                    percent,
                    charging: Some(true)
                }))
                .is_none()
            );
        }
        let empty = gauge(0, None);
        assert_eq!(empty.fill(), 0.);
        assert_eq!(empty.color(), DANGER);
        assert!(!empty.charging);
    }

    #[test]
    fn fill_is_monotone_and_thresholds_and_charging_are_consistent() {
        for percent in 1..=100 {
            let plain = gauge(percent, Some(false));
            let charging = gauge(percent, Some(true));
            assert!((1. ..=INNER).contains(&plain.fill()));
            assert!(plain.fill() >= gauge(percent - 1, None).fill());
            assert_eq!(plain.fill(), charging.fill());
            assert_eq!(charging.color(), GOOD);
            assert!(charging.charging && !plain.charging);
        }
        assert_eq!(gauge(10, None).color(), DANGER);
        assert_eq!(gauge(11, None).color(), WARNING);
        assert_eq!(gauge(20, None).color(), WARNING);
        assert_eq!(gauge(21, None).color(), TEXT);
        assert_eq!(gauge(50, None).fill(), INNER / 2.);
        assert_eq!(gauge(100, Some(false)).fill(), INNER);
    }
}
