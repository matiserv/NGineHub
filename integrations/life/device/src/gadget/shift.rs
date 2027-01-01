//! Temporary, single-axis HID++ resolution. Use the same session as the
//! settings editor without taking ownership or touching the onboard profile.
use super::{Feature, HOST_MODE, Kind, Session, Talk, feature};
use anyhow::{Context, Result, ensure};

pub struct DpiShift {
    feature: Feature,
    original: u16,
    requested: u16,
    profile: Option<[u8; 2]>,
}

impl<T: Talk> Session<T> {
    pub fn supports_dpi_shift(&self) -> bool {
        self.gadget.kind == Kind::Mouse
            && self.gadget.dpi.is_some()
            && !self.talk.wireless()
            && (self.onboard.is_none() || self.host)
            && matches!(self.find(feature::DPI_EXTENDED), Ok(None))
            && matches!(self.find(feature::DPI), Ok(Some(_)))
            && self.shift_profile().is_ok()
    }

    fn shift_profile(&self) -> Result<Option<[u8; 2]>> {
        let Some(onboard) = self.onboard else {
            return Ok(None);
        };
        ensure!(
            self.host && self.call(onboard, 2, &[])?[0] == HOST_MODE,
            "mouse left host mode"
        );
        let [bank, page, ..] = self.call(onboard, 4, &[])?;
        ensure!(page != 0, "missing active profile");
        Ok(Some([bank, page]))
    }

    fn current_dpi(&self, feature: Feature) -> Result<u16> {
        let [sensor, high, low, ..] = self.call(feature, 2, &[self.sensor()])?;
        ensure!(sensor == self.sensor(), "wrong DPI sensor");
        Ok(u16::from_be_bytes([high, low]))
    }

    fn set_current_dpi(&self, feature: Feature, resolution: u16) -> Result<()> {
        let [high, low] = resolution.to_be_bytes();
        let sent = self.call(feature, 3, &[self.sensor(), high, low]);
        // A missing acknowledgement alone does not mean the SET was lost.
        // Preserve the lease on a confirmed SET even if a subsequent GET
        // times out. Release always reads the sensor before writing.
        if sent.is_err() && self.current_dpi(feature)? != resolution {
            sent?;
        }
        Ok(())
    }

    pub fn begin_shift(&self, dpi: u16, held: impl Fn() -> bool) -> Result<Option<DpiShift>> {
        if !self.gadget.dpi_shift || !held() {
            return Ok(None);
        }
        let dial = self.gadget.dpi.as_ref().context("missing DPI options")?;
        let Some(requested) = dial.options.iter().copied().min_by_key(|n| n.abs_diff(dpi)) else {
            return Ok(None);
        };
        let feature = self.find(feature::DPI)?.context("missing HID++ DPI")?;
        let profile = self.shift_profile()?;
        let original = self.current_dpi(feature)?;
        if original == requested || !dial.options.contains(&original) || !held() {
            return Ok(None);
        }
        self.set_current_dpi(feature, requested)?;
        Ok(Some(DpiShift {
            feature,
            original,
            requested,
            profile,
        }))
    }

    pub fn end_shift(&self, shift: DpiShift) -> Result<()> {
        if self.shift_profile()? == shift.profile
            && self.current_dpi(shift.feature)? == shift.requested
        {
            self.set_current_dpi(shift.feature, shift.original)?;
            ensure!(
                self.current_dpi(shift.feature)? == shift.original,
                "DPI restore not confirmed"
            );
        }
        Ok(())
    }
}
