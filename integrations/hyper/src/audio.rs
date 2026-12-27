//! Czułość mikrofonów i głośność słuchawek (Windows Core Audio).

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
    eCapture, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, STGM_READ,
};
use windows::core::{GUID, PCWSTR, Result, implement};

use crate::Event;
use crate::devices::{self, Model};
use crate::protocol::Change;

/// Ścieżka urządzenia USB, do którego należy punkt końcowy audio.
const DEVICE_INSTANCE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc),
    pid: 2,
};

/// Dźwięk pojawia się w systemie chwilę po HID, więc szukamy go ponownie.
const RETRY: Duration = Duration::from_secs(2);
const SETTLE: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// 0.0–1.0, tak jak suwak w Windows.
    pub value: f32,
    pub db: f32,
    pub muted: bool,
}

/// Suwak w Windows, którym steruje panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Czułość mikrofonu.
    Gain,
    /// Głośność słuchawek.
    Volume,
}

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Attach(&'static Model),
    Detach(&'static Model),
    Set(&'static Model, Side, f32),
    /// Wyciszenie mikrofonu w samym Windows.
    Mute(&'static Model, bool),
    Changed(&'static Model, Side),
    Rescan,
    Shutdown,
}

pub fn spawn(events: async_channel::Sender<Event>) -> Sender<Command> {
    let (tx, rx) = channel();
    let notify = tx.clone();
    thread::spawn(move || {
        // Nie uruchamiamy COM, gdy użytkownik ma tylko mysz lub klawiaturę.
        while let Ok(command) = rx.recv() {
            match command {
                Command::Attach(model) => match run(model, &events, &rx, &notify) {
                    Ok(Exit::Shutdown) => break,
                    Ok(Exit::Idle) => {}
                    Err(error) => ngine_core::trace::error("hyper audio", error),
                },
                Command::Shutdown => break,
                _ => {}
            }
        }
    });
    tx
}

/// Karta dźwiękowa jednego urządzenia.
struct Card {
    model: &'static Model,
    gain: Option<Endpoint>,
    volume: Option<Endpoint>,
    settle_until: Instant,
}

impl Card {
    fn new(model: &'static Model) -> Self {
        Self {
            model,
            gain: None,
            volume: None,
            settle_until: Instant::now() + SETTLE,
        }
    }

    fn settling(&self) -> bool {
        (self.gain.is_none() || self.volume.is_none()) && Instant::now() < self.settle_until
    }

    fn side(&self, side: Side) -> Option<&Endpoint> {
        match side {
            Side::Gain => self.gain.as_ref(),
            Side::Volume => self.volume.as_ref(),
        }
    }

    fn publish(&self, side: Side, events: &async_channel::Sender<Event>) {
        let level = self.side(side).and_then(Endpoint::level);
        let change = match side {
            Side::Gain => Change::Gain(level),
            Side::Volume => Change::Volume(level),
        };
        let _ = events.send_blocking(Event::Audio(self.model, change));
    }
}

struct Apartment;

enum Exit {
    Idle,
    Shutdown,
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn run(
    first: &'static Model,
    events: &async_channel::Sender<Event>,
    rx: &Receiver<Command>,
    notify: &Sender<Command>,
) -> Result<Exit> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _apartment = Apartment;
    let devices: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    let topology: IMMNotificationClient = Topology(notify.clone()).into();
    let subscribed = unsafe { devices.RegisterEndpointNotificationCallback(&topology) }.is_ok();
    let scan = |card: &mut Card| {
        let find = |side| {
            Endpoint::find(&devices, card.model, side, notify)
                .ok()
                .flatten()
        };
        card.gain = find(Side::Gain);
        card.volume = find(Side::Volume);
        card.publish(Side::Gain, events);
        card.publish(Side::Volume, events);
    };

    let mut cards = vec![Card::new(first)];
    scan(&mut cards[0]);
    let exit = loop {
        if cards.is_empty() {
            break Exit::Idle;
        }
        let settling = cards.iter().any(Card::settling);
        let command = if settling {
            rx.recv_timeout(RETRY)
        } else if !subscribed {
            rx.recv_timeout(Duration::from_secs(60))
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let card = |model| cards.iter().find(move |card| card.model == model);
        match command {
            Ok(Command::Set(model, side, value)) => {
                if let Some(card) = card(model)
                    && let Some(endpoint) = card.side(side)
                {
                    let volume = &endpoint.volume;
                    let value = value.clamp(0.0, 1.0);
                    let _ = unsafe { volume.SetMasterVolumeLevelScalar(value, std::ptr::null()) };
                    card.publish(side, events);
                }
            }
            Ok(Command::Mute(model, on)) => {
                if let Some(card) = card(model)
                    && let Some(endpoint) = &card.gain
                {
                    let _ = unsafe { endpoint.volume.SetMute(on, std::ptr::null()) };
                    card.publish(Side::Gain, events);
                }
            }
            Ok(Command::Changed(model, side)) => {
                if let Some(card) = card(model) {
                    card.publish(side, events);
                }
            }
            Ok(Command::Attach(model)) => {
                cards.retain(|card| card.model != model);
                let mut card = Card::new(model);
                scan(&mut card);
                cards.push(card);
            }
            Ok(Command::Detach(model)) => cards.retain(|card| card.model != model),
            Ok(Command::Rescan) => {
                for card in &mut cards {
                    card.settle_until = Instant::now() + SETTLE;
                    scan(card);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                for card in &mut cards {
                    if !settling || card.settling() {
                        scan(card);
                    }
                }
            }
            Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break Exit::Shutdown,
        }
    };
    if subscribed
        && let Err(error) = unsafe { devices.UnregisterEndpointNotificationCallback(&topology) }
    {
        let text = format_args!("notifications not unregistered: {error}");
        ngine_core::trace::error("hyper audio", text);
        // MMDevice nie przejmuje referencji klienta. Windows może go jeszcze wywołać.
        std::mem::forget(topology);
    }
    Ok(exit)
}

struct Endpoint {
    volume: IAudioEndpointVolume,
    listener: IAudioEndpointVolumeCallback,
}

impl Endpoint {
    fn find(
        devices: &IMMDeviceEnumerator,
        model: &'static Model,
        side: Side,
        notify: &Sender<Command>,
    ) -> Result<Option<Self>> {
        unsafe {
            let flow = match side {
                Side::Gain => eCapture,
                Side::Volume => eRender,
            };
            let list = devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
            let mut matching = None;
            for index in 0..list.GetCount()? {
                // Brak właściwości w innej karcie lub jej odłączenie podczas
                // przeglądania listy nie może ukryć następnego mikrofonu.
                let Ok(device) = list.Item(index) else {
                    continue;
                };
                let Ok(instance) = device
                    .OpenPropertyStore(STGM_READ)
                    .and_then(|store| store.GetValue(&DEVICE_INSTANCE))
                else {
                    continue;
                };
                if !devices::matches(&instance.to_string(), model.audio) {
                    continue;
                }
                // This old per-model view has no instance selection. Use the
                // common Windows endpoint page for Game/Chat and duplicate units.
                if matching.replace(device).is_some() {
                    return Ok(None);
                }
            }
            if let Some(device) = matching {
                let Ok(volume) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else {
                    return Ok(None);
                };
                let listener: IAudioEndpointVolumeCallback =
                    Listener(notify.clone(), model, side).into();
                if volume.RegisterControlChangeNotify(&listener).is_err() {
                    return Ok(None);
                }
                return Ok(Some(Self { volume, listener }));
            }
        }
        Ok(None)
    }

    fn level(&self) -> Option<Level> {
        unsafe {
            Some(Level {
                value: self.volume.GetMasterVolumeLevelScalar().ok()?,
                db: self.volume.GetMasterVolumeLevel().ok()?,
                muted: self.volume.GetMute().ok()?.as_bool(),
            })
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.listener) };
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct Listener(Sender<Command>, &'static Model, Side);

impl IAudioEndpointVolumeCallback_Impl for Listener_Impl {
    fn OnNotify(&self, _data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let _ = self.0.send(Command::Changed(self.1, self.2));
        Ok(())
    }
}

/// Windows potrafi włączyć ponownie samo audio bez ponownego podłączenia HID.
/// Callback tylko zleca pracę. Zmiany subskrypcji wykonuje wątek audio.
#[implement(IMMNotificationClient)]
struct Topology(Sender<Command>);

impl Topology_Impl {
    fn changed(&self) -> Result<()> {
        let _ = self.0.send(Command::Rescan);
        Ok(())
    }
}

impl IMMNotificationClient_Impl for Topology_Impl {
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.changed()
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.changed()
    }

    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.changed()
    }

    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::matches;
    use crate::models::MODELS;

    #[test]
    fn searching_for_a_disabled_audio_endpoint_is_time_limited() {
        let mut card = Card::new(&MODELS[0]);
        assert!(card.settling());
        card.settle_until = Instant::now();
        assert!(!card.settling());
    }

    #[test]
    fn recognises_only_the_attached_microphone() {
        let audio = MODELS[0].audio;
        for ours in [
            r"{1}.USB\VID_03F0&PID_07B4&MI_00\8&6906D28&0&0000",
            r"{1}.usb\vid_03f0&pid_07af&mi_00\8&6906d28&0&0000",
        ] {
            assert!(matches(ours, audio));
        }
        for foreign in [
            r"{1}.USB\VID_1038&PID_12E0&MI_00\7&76964B0&0&0000",
            r"{1}.USB\VID_03F0&PID_0A8C&MI_00\7&76964B0&0&0000",
            "",
        ] {
            assert!(!matches(foreign, audio));
        }
    }
}
