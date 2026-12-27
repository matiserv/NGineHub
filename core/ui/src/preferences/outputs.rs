//! Device-specific switches. A saved override follows the connector name
//! across changes in strip length, independently of its alias or color order.
use super::*;
use crate::rgb_outputs::{Map, Port};
use ngine_core::lights::{aliases, outputs};

/// Use the same physical port and alias as the length and colour editors.
/// Empty connectors remain editable, but have no active zone to switch.
pub(super) struct Zones<'a> {
    pub key: &'a str,
    pub map: &'a Map,
    pub names: Option<&'a aliases::Names>,
    pub saving: bool,
    pub saved: &'a outputs::Settings,
}

impl Zones<'_> {
    fn state(&self, port: &Port) -> Option<bool> {
        (port.count > 0).then(|| self.map.enabled(self.saved, self.key, port))
    }

    fn caption(&self, port: &Port, name: String) -> (String, String) {
        let alias = self.names.and_then(|names| names.get(&port.alias_id()));
        let label = alias.cloned().unwrap_or_else(|| name.clone());
        let note = if self.map.fusion && (alias.is_some() || self.map.logo == Some(port.start)) {
            t!("lights.channel_number", port.start + 1)
        } else if alias.is_some() {
            name
        } else {
            String::new()
        };
        (label, note)
    }

    pub(super) fn control(
        &self,
        port: &Port,
        name: String,
        cx: &mut Context<Settings>,
    ) -> gpui::Div {
        let (label, note) = self.caption(port, name);
        let cell = column().flex_1().min_w(px(174.));
        let Some(on) = self.state(port) else {
            return cell
                .child(label)
                .when(!note.is_empty(), |v| v.child(hint(note)));
        };
        let (key, id) = (self.key.to_owned(), port.id.clone());
        cell.child(switch_enabled(
            format!("zone/{key}/{id}"),
            label,
            note,
            on,
            !self.saving,
            cx,
            move |view, cx| view.set_output(key.clone(), Some((id.clone(), !on)), cx),
        ))
    }
}

impl Settings {
    pub(super) fn set_output(
        &mut self,
        device: String,
        update: Option<(String, bool)>,
        cx: &mut Context<Self>,
    ) {
        if self.saving_output {
            return;
        }
        self.saving_output = true;
        if self.notice == Some(t!("lights.outputs_error")) {
            self.notice = None;
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    outputs::save(
                        &device,
                        update.as_ref().map(|(id, value)| (id.as_str(), *value)),
                    )
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.saving_output = false;
                if view.tab == Tab::Channels && result.is_err() {
                    view.notice = Some(t!("lights.outputs_error"));
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(windows)]
pub(super) fn virtual_outputs() -> Option<gpui::Div> {
    virtual_card(crate::windows_devices::virtual_outputs())
}

#[cfg(any(windows, test))]
fn virtual_card(endpoints: Vec<(String, usize)>) -> Option<gpui::Div> {
    if endpoints.is_empty() {
        return None;
    }
    Some(
        card(t!("lights.virtual_outputs"))
            .child(hint(t!("lights.virtual_outputs_info")))
            .children(endpoints.into_iter().map(|(name, count)| {
                row()
                    .flex_wrap()
                    .justify_between()
                    .gap_2()
                    .child(div().min_w_0().child(name))
                    .child(hint(format!("{count} LED")))
            })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::openrgb::{Family, LedZone};

    #[test]
    fn empty_connectors_keep_their_place_without_a_switch() {
        let map = Map::controller(
            Family::Razer,
            Part::Strip,
            &ngine_core::lights::Shape::line(Part::Strip, 8),
            &[
                LedZone {
                    name: "A".into(),
                    start: 0,
                    count: 0,
                },
                LedZone {
                    name: "B".into(),
                    start: 0,
                    count: 8,
                },
            ],
        );
        let names = aliases::Names::from([("output/B".into(), "Desk".into())]);
        let zones = Zones {
            key: "strip/test",
            map: &map,
            names: Some(&names),
            saving: false,
            saved: &outputs::Settings::default(),
        };
        assert_eq!(zones.state(&map.ports[0]), None);
        assert_eq!(zones.state(&map.ports[1]), Some(true));
        assert_eq!(
            zones.caption(&map.ports[1], "B".into()),
            ("Desk".into(), "B".into())
        );
    }

    #[test]
    fn fusion_logo_keeps_its_physical_number_and_default_mask() {
        let ports = (0..5)
            .map(|start| LedZone {
                name: format!("GPU zone {}", start + 1),
                start,
                count: 1,
            })
            .collect::<Vec<_>>();
        let mut map = Map::controller(
            Family::Gigabyte,
            Part::Gpu,
            &ngine_core::lights::Shape::line(Part::Gpu, 5),
            &ports,
        );
        map.logo = Some(4);
        let zones = Zones {
            key: "gpu/test",
            map: &map,
            names: None,
            saving: false,
            saved: &outputs::Settings::default(),
        };
        assert_eq!(zones.state(&map.ports[0]), Some(false));
        assert_eq!(zones.state(&map.ports[4]), Some(true));
        assert_eq!(
            zones.caption(&map.ports[4], "Logo".into()).1,
            t!("lights.channel_number", 5)
        );
    }

    #[test]
    fn virtual_outputs_need_no_physical_controller() {
        assert!(virtual_card(vec![]).is_none());
        assert!(virtual_card(vec![("Windows Dynamic Lighting".into(), 6)]).is_some());
    }
}
