//! Windows endpoint controls. Keep the opaque endpoint ID and data flow,
//! never route by product name or by the first device with a matching PID.
use super::*;
use windows::Win32::{
    Devices::FunctionDiscovery::{PKEY_Device_ContainerId, PKEY_Device_InstanceId},
    Media::Audio::{ERole, Endpoints::IAudioEndpointVolume, eCommunications, eConsole},
    System::Com::StructuredStorage::PropVariantToGUID,
};
use windows::core::GUID;
#[path = "monitor.rs"]
mod monitor;
pub use monitor::{Control, Monitor};
#[path = "policy.rs"]
mod policy;
pub use policy::set_default;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    id: String,
    pub input: bool,
    pub container: Option<GUID>,
}

impl Target {
    /// Opaque Windows identity for local equality checks, never a caption.
    pub fn endpoint_id(&self) -> &str {
        &self.id
    }
}

#[derive(Clone, Debug)]
pub struct Level {
    pub endpoint: Target,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    pub peak: Option<f32>,
    pub hardware: Option<u32>,
    pub default: bool,
    pub chat: bool,
    pub monitor: Option<Monitor>,
}

#[derive(Clone, Copy)]
pub enum Change {
    Adjust(i8),
    Volume(u8),
    Monitor(Monitor, Control),
    Mute(bool),
    Default,
    Communications,
}

fn container(device: &IMMDevice) -> Option<GUID> {
    // SAFETY: property values own their data until converted, the store is read-only.
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        store
            .GetValue(&PKEY_Device_ContainerId)
            .ok()
            .and_then(|v| PropVariantToGUID(&v).ok())
            .filter(|id| {
                *id != GUID::zeroed()
                    && *id != GUID::from_u128(0x00000000_0000_0000_ffff_ffffffffffff)
            })
            .or_else(|| {
                crate::adapters::container_id(
                    &store.GetValue(&PKEY_Device_InstanceId).ok()?.to_string(),
                )
            })
    }
}

fn describe(device: &IMMDevice, input: bool) -> Option<Target> {
    let id = endpoint_id(device).ok()?;
    (!id.is_empty() && valid(&id)).then(|| Target {
        id,
        input,
        container: container(device),
    })
}

/// Reject a missing, disconnected or ambiguous endpoint. This check is read-only.
pub fn output_container(route: u64) -> Option<GUID> {
    let _apartment = Apartment::enter().ok()?;
    let devices = enumerator().ok()?;
    // SAFETY: all interface references are scoped to this apartment.
    unsafe {
        let entries = devices
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .ok()?;
        let mut found = None;
        for i in 0..entries.GetCount().ok()? {
            let device = entries.Item(i).ok()?;
            if endpoint_id(&device).is_ok_and(|id| crate::chatmix::route_key(&id) == route) {
                if found.is_some() {
                    return None;
                }
                found = Some(container(&device)?);
            }
        }
        found
    }
}

fn scalar(current: f32, points: i8) -> f32 {
    (current + f32::from(points) / 100.).clamp(0., 1.)
}

/// Read the meter only. No capture stream or samples are requested.
pub fn query(change: Option<(Target, Change)>, inspect: Option<&Target>) -> io::Result<Vec<Level>> {
    query_checked(change, inspect, None, || true)
}

/// Re-check an endpoint snapshot and the caller's lease at the actual write.
/// A pending edit must not follow an endpoint or default-role change.
pub fn apply_if(
    before: &Level,
    change: Change,
    active: impl Fn() -> bool,
) -> io::Result<Vec<Level>> {
    query_checked(
        Some((before.endpoint.clone(), change)),
        None,
        Some(before),
        active,
    )
}

fn query_checked(
    change: Option<(Target, Change)>,
    inspect: Option<&Target>,
    expected: Option<&Level>,
    active: impl Fn() -> bool,
) -> io::Result<Vec<Level>> {
    let _apartment = Apartment::enter()?;
    let devices = enumerator()?;
    let mut list = Vec::new();
    let mut applied = false;
    for (flow, input) in [(eRender, false), (eCapture, true)] {
        let default = |role| {
            unsafe { devices.GetDefaultAudioEndpoint(flow, role) }
                .ok()
                .and_then(|d| endpoint_id(&d).ok())
        };
        let mut main = default(eMultimedia);
        let mut chat = default(eCommunications);
        // SAFETY: all interfaces and returned buffers stay in this COM apartment.
        unsafe {
            let endpoints = devices
                .EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)
                .map_err(io::Error::other)?;
            for i in 0..endpoints.GetCount().map_err(io::Error::other)? {
                let Ok(device) = endpoints.Item(i) else {
                    continue;
                };
                let Some(endpoint) = describe(&device, input) else {
                    continue;
                };
                let Ok(level) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else {
                    continue;
                };
                if let Some((target, action)) = &change
                    && *target == endpoint
                    && !applied
                {
                    if let Some(previous) = expected {
                        let volume = level
                            .GetMasterVolumeLevelScalar()
                            .map_err(io::Error::other)?;
                        let muted = level.GetMute().map_err(io::Error::other)?.as_bool();
                        if previous.volume != volume
                            || previous.muted != muted
                            || previous.default != (main.as_ref() == Some(&target.id))
                            || previous.chat != (chat.as_ref() == Some(&target.id))
                        {
                            return Err(io::ErrorKind::AlreadyExists.into());
                        }
                    }
                    if !active() {
                        return Err(io::ErrorKind::PermissionDenied.into());
                    }
                    match action {
                        Change::Monitor(previous, action) => {
                            if input
                                || target.container.is_none()
                                || inspect != Some(target)
                                || monitor::apply(&device, *previous, *action).is_none()
                            {
                                return Err(io::ErrorKind::InvalidData.into());
                            }
                            Ok(())
                        }
                        Change::Mute(mute) => level.SetMute(*mute, std::ptr::null()),
                        Change::Volume(value) => {
                            if *value > 100 {
                                return Err(io::ErrorKind::InvalidInput.into());
                            }
                            level.SetMasterVolumeLevelScalar(
                                f32::from(*value) / 100.,
                                std::ptr::null(),
                            )
                        }
                        Change::Adjust(step) => level.GetMasterVolumeLevelScalar().and_then(|v| {
                            level.SetMasterVolumeLevelScalar(scalar(v, *step), std::ptr::null())
                        }),
                        Change::Default => {
                            set_default(&target.id, eConsole).map_err(io::Error::other)?;
                            if !active() {
                                return Err(io::Error::other("partial default audio update"));
                            }
                            set_default(&target.id, eMultimedia)
                        }
                        Change::Communications => set_default(&target.id, eCommunications),
                    }
                    .map_err(io::Error::other)?;
                    applied = true;
                    main = default(eMultimedia);
                    chat = default(eCommunications);
                }
                let (Ok(volume), Ok(mute)) = (level.GetMasterVolumeLevelScalar(), level.GetMute())
                else {
                    continue;
                };
                let Ok(name) = device
                    .OpenPropertyStore(STGM_READ)
                    .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
                else {
                    continue;
                };
                let meter = device
                    .Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
                    .ok();
                let peak = meter.as_ref().and_then(|m| m.GetPeakValue().ok());
                let hardware = level.QueryHardwareSupport().ok().map(|bits| {
                    (bits & 3)
                        | meter
                            .as_ref()
                            .and_then(|m| m.QueryHardwareSupport().ok())
                            .unwrap_or_default()
                            & 4
                });
                list.push(Level {
                    default: main.as_ref() == Some(&endpoint.id),
                    chat: chat.as_ref() == Some(&endpoint.id),
                    monitor: if !input && endpoint.container.is_some() && inspect == Some(&endpoint)
                    {
                        monitor::read(&device)
                    } else {
                        None
                    },
                    endpoint,
                    name: name.to_string(),
                    volume,
                    muted: mute.as_bool(),
                    peak,
                    hardware,
                });
            }
        }
    }
    if change.is_some() && !applied {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "read-only check against live Windows endpoints"]
    fn rejected_lease_prevents_write() {
        let levels = query(None, None).unwrap();
        assert!(!levels.is_empty());
        for level in levels {
            let err = apply_if(&level, Change::Mute(level.muted), || false).unwrap_err();
            assert!(matches!(
                err.kind(),
                io::ErrorKind::PermissionDenied | io::ErrorKind::AlreadyExists
            ));
        }
    }

    #[test]
    fn separate_flow_game_chat_and_duplicates() {
        let a = Target {
            id: "game".into(),
            input: false,
            container: Some(GUID::from_u128(1)),
        };
        assert_ne!(
            a,
            Target {
                id: "chat".into(),
                ..a.clone()
            }
        );
        assert_ne!(
            a,
            Target {
                input: true,
                ..a.clone()
            }
        );
        assert_ne!(
            a,
            Target {
                container: Some(GUID::from_u128(2)),
                ..a.clone()
            }
        );
        assert_eq!(scalar(0.01, -5), 0.);
        assert_eq!(scalar(0.99, 5), 1.);
    }
}
