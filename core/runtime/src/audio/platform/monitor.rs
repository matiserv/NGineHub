//! Hardware sidetone. Follow the playback topology back to a real summing
//! junction. Master volume and the capture path must never become sidetone.
use super::{CLSCTX_ALL, IMMDevice};
use windows::{
    Win32::Media::{
        Audio::{IAudioMute, IAudioVolumeLevel, IDeviceTopology, IPart},
        KernelStreaming::*,
    },
    core::{GUID, Interface},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    junction: u32,
    mic: u32,
    gain_id: Option<u32>,
    mute_id: Option<u32>,
    pub level: Option<f32>,
    pub muted: Option<bool>,
}
#[derive(Clone, Copy)]
pub enum Control {
    Level(bool),
    Mute(bool),
}

fn microphone(id: GUID) -> bool {
    [
        KSNODETYPE_MICROPHONE,
        KSNODETYPE_DESKTOP_MICROPHONE,
        KSNODETYPE_PERSONAL_MICROPHONE,
        KSNODETYPE_OMNI_DIRECTIONAL_MICROPHONE,
        KSNODETYPE_MICROPHONE_ARRAY,
        KSNODETYPE_PROCESSING_MICROPHONE_ARRAY,
    ]
    .contains(&id)
}
fn activate<T: Interface>(part: &IPart) -> Option<T> {
    let mut raw = std::ptr::null_mut();
    // SAFETY: IID and returned owned COM interface have the same T. All
    // references are used in the worker's apartment and released on return.
    unsafe {
        part.Activate(CLSCTX_ALL.0, &T::IID, Some(&mut raw)).ok()?;
        (!raw.is_null()).then(|| T::from_raw(raw))
    }
}
struct Path {
    info: Monitor,
    gain: Option<IAudioVolumeLevel>,
    mute: Option<IAudioMute>,
}

fn uniform(values: &[f32]) -> Option<f32> {
    let &v = values.first()?;
    (v.is_finite() && values.iter().all(|other| *other == v)).then_some(v)
}
fn channel_level(gain: &IAudioVolumeLevel) -> Option<f32> {
    // SAFETY: the provider defines channel count, capped before allocation.
    unsafe {
        let n = gain.GetChannelCount().ok()?;
        if !(1..=8).contains(&n) {
            return None;
        }
        uniform(
            &(0..n)
                .map(|i| gain.GetLevel(i))
                .collect::<Result<Vec<_>, _>>()
                .ok()?,
        )
    }
}

fn branch(junction: u32, mut part: IPart) -> Option<Path> {
    let mut path = Path {
        info: Monitor {
            junction,
            mic: 0,
            gain_id: None,
            mute_id: None,
            level: None,
            muted: None,
        },
        gain: None,
        mute: None,
    };
    // SAFETY: only follow in-bounds parts in this topology. A bounded walk
    // rejects cycles, forks to capture and multiple controls of the same kind.
    unsafe {
        for _ in 0..24 {
            let kind = part.GetSubType().ok()?;
            let id = part.GetLocalId().ok()?;
            if microphone(kind) {
                path.info.mic = id;
                return Some(path);
            }
            if part.EnumPartsOutgoing().ok()?.GetCount().ok()? != 1 {
                return None;
            }
            if kind == KSNODETYPE_VOLUME {
                if path.info.gain_id.replace(id).is_some() {
                    return None;
                }
                path.gain = activate(&part);
                path.info.level = path.gain.as_ref().and_then(channel_level);
            } else if kind == KSNODETYPE_MUTE {
                if path.info.mute_id.replace(id).is_some() {
                    return None;
                }
                path.mute = activate(&part);
                path.info.muted = path
                    .mute
                    .as_ref()
                    .and_then(|mute| mute.GetMute().ok())
                    .map(|b| b.as_bool());
            }
            let incoming = part.EnumPartsIncoming().ok()?;
            if incoming.GetCount().ok()? != 1 {
                return None;
            }
            part = incoming.GetPart(0).ok()?;
        }
    }
    None
}

fn find(device: &IMMDevice) -> Option<Path> {
    // SAFETY: the endpoint has exactly one adapter connector. Only inspect
    // playback-side parts in this apartment, never connect or disconnect them.
    unsafe {
        let topology: IDeviceTopology = device.Activate(CLSCTX_ALL, None).ok()?;
        if topology.GetConnectorCount().ok()? != 1 {
            return None;
        }
        let mut part: IPart = topology
            .GetConnector(0)
            .ok()?
            .GetConnectedTo()
            .ok()?
            .cast()
            .ok()?;
        for _ in 0..24 {
            let list = part.EnumPartsIncoming().ok()?;
            let n = list.GetCount().ok()?;
            if n == 1 {
                part = list.GetPart(0).ok()?;
                continue;
            }
            let kind = part.GetSubType().ok()?;
            if !(2..=16).contains(&n) || (kind != KSNODETYPE_SUM && kind != KSNODETYPE_SUPERMIX) {
                return None;
            }
            let junction = part.GetLocalId().ok()?;
            let mut selected = None;
            for i in 0..n {
                if let Some(path) = branch(junction, list.GetPart(i).ok()?) {
                    if selected.is_some() {
                        return None;
                    }
                    selected = Some(path);
                }
            }
            return selected.filter(|p| p.info.level.is_some() || p.info.muted.is_some());
        }
    }
    None
}
pub(super) fn read(device: &IMMDevice) -> Option<Monitor> {
    Some(find(device)?.info)
}

fn next(current: f32, min: f32, max: f32, step: f32, up: bool) -> Option<f32> {
    if ![current, min, max, step].into_iter().all(f32::is_finite)
        || !(min..=max).contains(&current)
        || step <= 0.
    {
        return None;
    }
    let value = current + if up { step } else { -step };
    (value != current && (min..=max).contains(&value)).then_some(value)
}
pub(super) fn apply(device: &IMMDevice, expected: Monitor, action: Control) -> Option<()> {
    let path = find(device)?;
    if path.info != expected {
        return None;
    }
    // SAFETY: the caller checked the endpoint, flow and physical container.
    // Re-validate identity and previous values before each explicit change.
    unsafe {
        match action {
            Control::Mute(value) => {
                if expected.muted != Some(!value) {
                    return None;
                }
                let mute = path.mute?;
                mute.SetMute(value, None).ok()?;
                (mute.GetMute().ok()?.as_bool() == value).then_some(())
            }
            Control::Level(up) => {
                let gain = path.gain?;
                let now = expected.level?;
                let n = gain.GetChannelCount().ok()?;
                if !(1..=8).contains(&n) {
                    return None;
                }
                let mut values = Vec::new();
                for i in 0..n {
                    let (mut min, mut max, mut step) = (0., 0., 0.);
                    gain.GetLevelRange(i, &mut min, &mut max, &mut step).ok()?;
                    values.push(next(now, min, max, step, up)?)
                }
                let target = uniform(&values)?;
                if channel_level(&gain) != Some(now) {
                    return None;
                }
                gain.SetLevelAllChannels(&values, None).ok()?;
                (channel_level(&gain) == Some(target)).then_some(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_microphone_terminal_qualifies() {
        assert!(microphone(KSNODETYPE_MICROPHONE));
        assert!(!microphone(KSNODETYPE_VOLUME));
        assert!(!microphone(KSNODETYPE_HEADSET));
    }
    #[test]
    fn keep_channel_balance_and_obey_db_limits() {
        assert_eq!(uniform(&[-6., -3.]), None);
        assert_eq!(uniform(&[-6., -6.]), Some(-6.));
        assert_eq!(next(-6., -64., 0., 0.5, true), Some(-5.5));
        assert_eq!(next(0., -64., 0., 0.5, true), None);
        assert_eq!(next(-64., -64., 0., 0.5, false), None);
        assert_eq!(next(-6., -64., 0., f32::NAN, false), None);
    }
}
