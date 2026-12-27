//! Seiren V2 Pro / X. CamyT1/T2 requires class control transfers on Windows.
use super::*;
use Setting::{HighPassFilter, MicrophoneMute, MicrophoneVolume, VolumeLimiter};

pub(super) fn supports(pid: u16) -> bool {
    matches!(pid, 0x0542 | 0x0543)
}

const FIELDS: [Setting; 4] = [
    MicrophoneVolume,
    MicrophoneMute,
    HighPassFilter,
    VolumeLimiter,
];
fn encode(key: Setting, v: Option<u8>) -> Result<[u8; 8], Error> {
    let cmd = FIELDS
        .iter()
        .position(|k| *k == key)
        .ok_or(Error::OtherModel)? as u8
        + 1;
    let value = v.unwrap_or_default();
    if value > if cmd == 1 { 100 } else { 1 } {
        return Err(Error::UnexpectedReply);
    }
    let mut p = [
        240,
        if v.is_some() { 0 } else { 16 },
        cmd,
        value,
        0,
        0,
        0,
        0,
    ];
    p[7] = p[..7].iter().fold(0u8, |s, b| s.wrapping_sub(*b));
    Ok(p)
}
fn parse(request: &[u8; 8], reply: &[u8; 8]) -> Option<u8> {
    (request[1] == 16
        && reply[0] == 240
        && reply[2] == request[2]
        && reply[3] <= if request[2] == 1 { 100 } else { 1 }
        && reply.iter().fold(0u8, |s, b| s.wrapping_add(*b)) == 0)
        .then_some(reply[3])
}

pub(super) struct Device {
    #[cfg(windows)]
    path: String,
    #[cfg(windows)]
    id: String,
    #[cfg(not(windows))]
    device: HidDevice,
}
impl Device {
    #[cfg(windows)]
    pub fn open(pid: u16, id: &str) -> Result<Self, Error> {
        let collections = hid::instance_collections(0x1532, pid, id)?;
        let mut paths = collections
            .iter()
            .filter_map(|i| i.path().to_str().ok())
            .filter(|p| hid::output_length(p) == Some(8));
        let path = paths.next().ok_or(Error::Unavailable)?;
        if paths.any(|p| p != path) {
            return Err(Error::Ambiguous);
        }
        Ok(Self {
            path: path.into(),
            id: id.into(),
        })
    }
    #[cfg(not(windows))]
    pub fn open(pid: u16, id: &str) -> Result<Self, Error> {
        let device = endpoint(pid, id, |i| i.usage_page() >= 0xff00)?;
        let mut descriptor = [0; 4096];
        let n = device
            .get_report_descriptor(&mut descriptor)
            .map_err(|_| Error::Unavailable)?;
        if !descriptor[..n].windows(2).any(|p| p == [0x85, 240]) {
            return Err(Error::UnexpectedReply);
        }
        Ok(Self { device })
    }
    #[cfg(windows)]
    fn exchange(&self, p: [u8; 8]) -> Result<u8, Error> {
        use std::{fs::OpenOptions, os::windows::io::AsRawHandle};
        use windows::Win32::{
            Devices::HumanInterfaceDevice::{HidD_GetInputReport, HidD_SetOutputReport},
            Foundation::HANDLE,
        };
        let _hold = hid::lent::enter(&self.id)
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Recorded)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.path)
            .map_err(|_| Error::Unavailable)?;
        if hid::usb_instance_for_hid(&self.path).as_deref() != Some(&self.id)
            || hid::output_length(&self.path) != Some(8)
        {
            return Err(Error::ChangedMeanwhile);
        }
        let handle = HANDLE(file.as_raw_handle());
        // SAFETY: the unique matching audio collection declares exactly eight output bytes.
        if !unsafe { HidD_SetOutputReport(handle, p.as_ptr().cast(), 8) } {
            return Err(Error::Unavailable);
        }
        if p[1] == 0 {
            return Ok(p[3]);
        }
        for _ in 0..5 {
            let mut answer = [0u8; 8];
            answer[0] = 240;
            std::thread::sleep(std::time::Duration::from_millis(30));
            // SAFETY: synchronous input, array and owned file outlive the transfer.
            if unsafe { HidD_GetInputReport(handle, answer.as_mut_ptr().cast(), 8) }
                && let Some(n) = parse(&p, &answer)
            {
                return Ok(n);
            }
        }
        Err(Error::UnexpectedReply)
    }
    #[cfg(not(windows))]
    fn exchange(&self, p: [u8; 8]) -> Result<u8, Error> {
        send(&self.device, &p, false)?;
        if p[1] == 0 {
            return Ok(p[3]);
        }
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_millis(30));
            let mut answer = [0u8; 8];
            answer[0] = 240;
            if self.device.get_input_report(&mut answer).ok() == Some(8)
                && let Some(n) = parse(&p, &answer)
            {
                return Ok(n);
            }
        }
        Err(Error::UnexpectedReply)
    }
    pub fn read(&self) -> Result<Settings, Error> {
        let mut s = settings();
        for key in FIELDS {
            let v = self.exchange(encode(key, None)?)?;
            let input = if key == MicrophoneVolume {
                Input::range(u32::from(v), 0..=100, 1, Unit::Percent)
            } else {
                Input::Toggle(v == 1)
            };
            s = s.with(key, input);
        }
        Ok(s)
    }
    pub fn change(&self, s: &Settings, key: Setting) -> Result<(), Error> {
        let value = if key == MicrophoneVolume {
            level(s, key, 100)?
        } else {
            u8::from(s.is_on(key).ok_or(Error::UnexpectedReply)?)
        };
        self.exchange(encode(key, Some(value))?)?;
        Ok(())
    }
}
#[test]
fn seiren_checks_opcode_checksum_and_ranges() {
    for (i, key) in FIELDS.into_iter().enumerate() {
        let q = encode(key, None).unwrap();
        assert_eq!(&q[..3], &[240, 16, 1 + i as u8]);
        let mut a = encode(key, Some(1)).unwrap();
        assert_eq!(parse(&q, &a), Some(1));
        a[7] ^= 1;
        assert_eq!(parse(&q, &a), None);
    }
    assert!(encode(MicrophoneMute, Some(2)).is_err());
    assert!(encode(MicrophoneVolume, Some(101)).is_err());
    assert!(encode(Setting::Haptics, Some(0)).is_err());
}
