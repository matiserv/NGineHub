use super::*;
use ngine_core::{
    config::Rgb,
    device::{Choice, Input, Origin, Setting, Settings, Storage, Unit},
    hid, t,
};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Devices::{
            Communication::*,
            DeviceAndDriverInstallation::{
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_ListW, CR_SUCCESS,
            },
        },
        Foundation::HANDLE,
    },
    core::{GUID, PCWSTR},
};

const COM: GUID = GUID::from_u128(0x86e0d1e0_8089_11d0_9ce4_08003e301f73);
const COLOUR: Setting = Setting::Colour(1);
pub(in crate::settings::audio) struct Port {
    file: File,
    dcb: DCB,
    timeouts: COMMTIMEOUTS,
    pending: Vec<u8>,
    colour: Rgb,
    _hold: hid::lent::Busy,
}
impl Drop for Port {
    fn drop(&mut self) {
        let handle = HANDLE(self.file.as_raw_handle());
        // SAFETY: the exclusively owned file is valid until after drop.
        unsafe {
            let _ = SetCommState(handle, &self.dcb);
            let _ = SetCommTimeouts(handle, &self.timeouts);
        }
    }
}
impl Port {
    pub fn open(id: &str) -> Result<Self, Error> {
        let hold = hid::lent::enter(id)
            .map_err(|_| Error::Recorded)?
            .ok_or(Error::Recorded)?;
        let mut paths = vec![0; 65536];
        // SAFETY: Configuration Manager writes a bounded UTF-16 MULTI_SZ.
        if unsafe {
            CM_Get_Device_Interface_ListW(
                &COM,
                PCWSTR::null(),
                &mut paths,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        } != CR_SUCCESS
        {
            return Err(Error::Unavailable);
        }
        let mut found = paths
            .split(|c| *c == 0)
            .take_while(|s| !s.is_empty())
            .filter_map(|s| String::from_utf16(s).ok())
            .filter(|s| path_matches(s) && hid::usb_instance_for_hid(s).as_deref() == Some(id));
        let path = found.next().ok_or(Error::Unavailable)?;
        if found.next().is_some() {
            return Err(Error::Ambiguous);
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&path)
            .map_err(|_| Error::Unavailable)?;
        if hid::usb_instance_for_hid(&path).as_deref() != Some(id) {
            return Err(Error::OtherModel);
        }
        let handle = HANDLE(file.as_raw_handle());
        let mut dcb = DCB {
            DCBlength: size_of::<DCB>() as u32,
            ..Default::default()
        };
        let mut timeouts = COMMTIMEOUTS::default();
        // SAFETY: handle belongs to this Port, both outputs are initialized.
        unsafe {
            GetCommState(handle, &mut dcb).map_err(|_| Error::Unavailable)?;
            GetCommTimeouts(handle, &mut timeouts).map_err(|_| Error::Unavailable)?;
        }
        let port = Self {
            file,
            dcb,
            timeouts,
            pending: Vec::new(),
            colour: Rgb(0, 0, 0),
            _hold: hold,
        };
        // fBinary + DTR_CONTROL_ENABLE + RTS_CONTROL_ENABLE. No flow control.
        let local = DCB {
            BaudRate: 9600,
            ByteSize: 8,
            Parity: NOPARITY,
            StopBits: ONESTOPBIT,
            _bitfield: 1 | (1 << 4) | (1 << 12),
            ..dcb
        };
        let bounded = COMMTIMEOUTS {
            ReadIntervalTimeout: 15,
            ReadTotalTimeoutConstant: 60,
            WriteTotalTimeoutConstant: 350,
            ..Default::default()
        };
        // SAFETY: scalar structures are copied on return. Drop restores both
        // values even when the second call fails.
        unsafe {
            SetCommState(handle, &local).map_err(|_| Error::Unavailable)?;
            SetCommTimeouts(handle, &bounded).map_err(|_| Error::Unavailable)?;
            PurgeComm(handle, PURGE_RXCLEAR).map_err(|_| Error::Unavailable)?;
        }
        Ok(port)
    }
    fn ask(&mut self, q: Command) -> Result<Payload, Error> {
        self.file.write_all(&q).map_err(|_| Error::Unavailable)?;
        let deadline = Instant::now() + Duration::from_millis(650);
        while Instant::now() < deadline {
            let mut buf = [0; 96];
            let n = self.file.read(&mut buf).map_err(|_| Error::Unavailable)?;
            self.pending.extend(&buf[..n]);
            if let Some(value) = reply(&q, &mut self.pending)? {
                return Ok(value);
            }
        }
        Err(Error::Asleep)
    }
    pub fn battery(&mut self) -> Result<Battery, Error> {
        let first = battery(self.ask(command(36, false, &[]))?)?;
        if first.percent != 0 {
            return Ok(first);
        }
        battery(self.ask(command(36, false, &[]))?)
    }
    pub fn recall(&mut self, before: &Settings, fresh: &mut Settings) {
        if let Some(rgb) = before.colour(COLOUR) {
            self.colour = rgb;
            fresh.set(COLOUR, ngine_core::device::Value::Colour(rgb));
        }
    }
    pub fn read(&mut self) -> Result<Settings, Error> {
        let power = self.battery()?;
        let side = self.ask(command(37, false, &[]))?;
        let delay = sleep(&self.ask(command(38, false, &[]))?)?;
        if side[0] > 1 || side[1] > 4 {
            return Err(Error::UnexpectedReply);
        }
        let percent = if side[0] == 0 { 0 } else { (side[1] + 1) * 20 };
        let mut settings = Settings::new(Storage::Device, Origin::Device)
            .with(
                Setting::Sidetone,
                Input::range(percent.into(), 0..=100, 20, Unit::Percent),
            )
            .with(
                Setting::SleepTime,
                Input::choice(
                    delay,
                    &Choice::list(&[
                        (0, t!("device.off")),
                        (15, "15 min"),
                        (16, "16 min"),
                        (17, "17 min"),
                        (18, "18 min"),
                        (19, "19 min"),
                        (20, "20 min"),
                        (21, "21 min"),
                        (22, "22 min"),
                        (23, "23 min"),
                        (24, "24 min"),
                        (25, "25 min"),
                        (26, "26 min"),
                        (27, "27 min"),
                        (28, "28 min"),
                        (29, "29 min"),
                        (30, "30 min"),
                        (31, "31 min"),
                        (32, "32 min"),
                        (33, "33 min"),
                        (34, "34 min"),
                        (35, "35 min"),
                        (36, "36 min"),
                        (37, "37 min"),
                        (38, "38 min"),
                        (39, "39 min"),
                        (40, "40 min"),
                        (41, "41 min"),
                        (42, "42 min"),
                        (43, "43 min"),
                        (44, "44 min"),
                        (45, "45 min"),
                        (46, "46 min"),
                        (47, "47 min"),
                        (48, "48 min"),
                        (49, "49 min"),
                        (50, "50 min"),
                        (51, "51 min"),
                        (52, "52 min"),
                        (53, "53 min"),
                        (54, "54 min"),
                        (55, "55 min"),
                        (56, "56 min"),
                        (57, "57 min"),
                        (58, "58 min"),
                        (59, "59 min"),
                        (60, "60 min"),
                    ]),
                ),
            );
        settings.battery_percent = Some(power.percent);
        settings.charging = power.charging;
        if power.charging == Some(false) {
            let h = self.ask(command(64, false, &[139]))?;
            if h[3] > 1 || !(1..=3).contains(&h[4]) {
                return Err(Error::UnexpectedReply);
            }
            settings = settings
                .with(Setting::Haptics, Input::Toggle(h[3] == 1))
                .with(
                    Setting::HapticsLevel,
                    Input::range(h[4].into(), 1..=3, 1, Unit::Level),
                )
                .with(COLOUR, Input::Colour(self.colour));
            settings.not_reported.push(COLOUR);
            settings.maybe_forgotten.push(COLOUR);
        }
        Ok(settings)
    }
    pub fn change(&mut self, s: &Settings, key: Setting) -> Result<(), Error> {
        let bad = Error::UnexpectedReply;
        let n = || s.number(key).ok_or(Error::UnexpectedReply);
        match key {
            Setting::Sidetone => {
                let old = self.ask(command(37, false, &[]))?;
                let p = n()?;
                if old[1] > 4 || p > 100 || p % 20 != 0 {
                    return Err(bad);
                }
                let level = if p == 0 { old[1] } else { (p / 20 - 1) as u8 };
                self.ask(command(37, true, &[u8::from(p != 0), level]))?;
            }
            Setting::SleepTime => {
                let old = self.ask(command(38, false, &[]))?;
                self.ask(command(38, true, &sleep_write(&old, n()?)?))?;
            }
            Setting::Haptics | Setting::HapticsLevel | COLOUR => {
                if self.battery()?.charging != Some(false) {
                    return Err(Error::ChangedMeanwhile);
                }
                if key == COLOUR {
                    let Rgb(r, g, b) = s.colour(key).ok_or(bad)?;
                    self.ask(command(64, true, &[140, 0, 0, 8, 0, r, g, b]))?;
                    self.colour = Rgb(r, g, b);
                    return Ok(());
                }
                let enabled = s.is_on(Setting::Haptics).ok_or(Error::UnexpectedReply)?;
                let level = s
                    .number(Setting::HapticsLevel)
                    .filter(|n| (1..=3).contains(n))
                    .ok_or(bad)?;
                self.ask(command(64, true, &[138, 0, enabled.into(), level as u8]))?;
            }
            _ => return Err(Error::OtherModel),
        }
        // Sidetone and haptics may briefly report the pre-write value.
        std::thread::sleep(Duration::from_millis(500));
        Ok(())
    }
}
