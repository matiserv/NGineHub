//! Device previews follow the port layout. Only Settings can resize ports.
use super::{Device, Panel};
use crate::hardware;
use gpui::App;
use ngine_core::{lights::zone_map, openrgb::Family};

pub(super) struct Monitor {
    family: Family,
    external: bool,
}

impl Monitor {
    pub fn new(entry: &crate::Integration, device: &Device, cx: &App) -> Option<Self> {
        let crate::RgbSupport::Controller(hardware) = entry.rgb? else {
            return None;
        };
        let family = hardware.family;
        let (session, _) = hardware::digital(family, device, cx)?;
        Some(Self {
            family,
            external: session.attached(),
        })
    }

    pub fn poll(&self, cx: &App) {
        if self.external {
            hardware::rescan(self.family, cx);
        }
    }
}

impl Panel {
    pub(super) fn update_zone_map(&mut self) {
        if self.digital.is_some()
            || (self.light.element == ngine_core::layout::Element::Strip
                && !self.physical_zones().is_empty())
        {
            self.light.zone_map = zone_map::layout(self.physical_zones());
            self.light.look.align_zones(&self.light.zone_map);
        } else {
            self.light.zone_map.clear();
        }
    }
}
