//! OS-reported peripheral batteries only. Never return the PC aggregate,
//! estimate a missing value, start pairing or write a GATT characteristic.
use super::{Apartment, DeviceInformation, HSTRING, adapters};
use crate::status::fresh::{Observation, Origin};
use ngine_core::device::Battery;
use windows::{
    Devices::{
        Bluetooth::{
            BluetoothCacheMode,
            GenericAttributeProfile::{GattCommunicationStatus, GattDeviceService},
        },
        Power::Battery as SystemBattery,
    },
    Storage::Streams::DataReader,
    System::Power::BatteryStatus,
    core::GUID,
};

fn percent(remaining: i32, full: i32) -> Option<u8> {
    if full <= 0 || !(0..=full).contains(&remaining) {
        return None;
    }
    Some(((i64::from(remaining) * 100 + i64::from(full) / 2) / i64::from(full)) as u8)
}

fn usb(id: &HSTRING) -> Option<Battery> {
    let device = SystemBattery::FromIdAsync(id).ok()?.join().ok()?;
    let report = device.GetReport().ok()?;
    let charging = match report.Status().ok()? {
        BatteryStatus::Charging => Some(true),
        BatteryStatus::Discharging => Some(false),
        BatteryStatus::Idle => None,
        _ => return None,
    };
    let remaining = report
        .RemainingCapacityInMilliwattHours()
        .ok()?
        .Value()
        .ok()?;
    let full = report
        .FullChargeCapacityInMilliwattHours()
        .ok()?
        .Value()
        .ok()?;
    Some(Battery {
        percent: percent(remaining, full)?,
        charging,
    })
}

fn bluetooth(id: &HSTRING) -> Option<Battery> {
    const LEVEL: GUID = GUID::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);
    let service = GattDeviceService::FromIdAsync(id).ok()?.join().ok()?;
    let result = service
        .GetCharacteristicsForUuidAsync(LEVEL)
        .ok()?
        .join()
        .ok()?;
    if result.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let list = result.Characteristics().ok()?;
    if list.Size().ok()? != 1 {
        return None;
    }
    let level = list.GetAt(0).ok()?;
    let read = level
        .ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)
        .ok()?
        .join()
        .ok()?;
    if read.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let value = read.Value().ok()?;
    if value.Length().ok()? != 1 {
        return None;
    }
    let percent = DataReader::FromBuffer(&value).ok()?.ReadByte().ok()?;
    (percent <= 100).then_some(Battery {
        percent,
        charging: None,
    })
}

pub(crate) fn collect(ble: bool) -> Vec<Observation> {
    let Some(_apartment) = Apartment::enter() else {
        return vec![];
    };
    let selector = if ble {
        GattDeviceService::GetDeviceSelectorFromShortId(0x180f)
    } else {
        SystemBattery::GetDeviceSelector()
    };
    let Ok(filter) = selector else { return vec![] };
    let Ok(list) = DeviceInformation::FindAllAsyncAqsFilter(&filter).and_then(|op| op.join())
    else {
        return vec![];
    };
    let mut readings = Vec::new();
    for index in 0..list.Size().unwrap_or_default().min(128) {
        let Ok(device) = list.GetAt(index) else {
            continue;
        };
        let Ok(id) = device.Id() else { continue };
        let path = id.to_string();
        let (instance, origin, reading) = if ble {
            // The USB ancestor of a BLE service can be the host radio.
            // Never merge all its peripherals under that adapter.
            (
                format!("ble-{}", adapters::interface_key(&path)),
                Origin::Ble,
                bluetooth(&id),
            )
        } else {
            let Some(instance) = adapters::usb_instance_for_hid(&path) else {
                continue;
            };
            (instance, Origin::Windows, usb(&id))
        };
        let name = device
            .Name()
            .ok()
            .map(|name| name.to_string())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| if ble { "Bluetooth LE" } else { "USB" }.into());
        readings.push(Observation::system(instance, name, origin, reading));
    }
    readings
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_empty_full_invalid_and_large_capacities() {
        assert_eq!(percent(0, 200), Some(0));
        assert_eq!(percent(150, 200), Some(75));
        assert_eq!(percent(i32::MAX, i32::MAX), Some(100));
        for (r, f) in [(0, 0), (-1, 500), (80, 70), (1, -1)] {
            assert_eq!(percent(r, f), None);
        }
    }
}
