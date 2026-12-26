//! Urządzenia dźwiękowe Windows: lista, strumienie, wybór domyślnych.

use std::ffi::c_void;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use steelngine_core::Device;
use windows::Win32::Devices::FunctionDiscovery::{
    PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, PROPERTYKEY, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE_ACTIVE, DEVICE_STATE_NOTPRESENT,
    EDataFlow, ERole, IAudioCaptureClient, IAudioClient, IAudioClient3, IAudioRenderClient,
    IMMDevice, IMMDeviceEnumerator, IMMEndpoint, MMDeviceEnumerator, WAVEFORMATEX,
    WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0, eCapture, eCommunications, eConsole, eMultimedia,
    eRender,
};
use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
};
use windows::Win32::System::Threading::{
    AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject,
};
use windows::core::{
    GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, interface, w,
};

use crate::dsp::Frame;

const CHANNELS: u16 = 2;
const RATE: u32 = 48_000;

/// COM trzeba włączyć w każdym wątku, który dotyka urządzeń.
pub fn init_thread() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// Pierwszeństwo, które Windows daje programom dźwiękowym.
pub fn boost_thread() {
    let mut task = 0;
    let _ = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task) };
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    Ok(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? })
}

fn id_of(device: &IMMDevice) -> Result<String> {
    unsafe {
        let raw = device.GetId()?;
        let id = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast::<c_void>()));
        Ok(id?)
    }
}

fn list(flow: EDataFlow) -> Result<Vec<Device>> {
    use steelngine_effect::Role;
    let role = if flow == eCapture {
        Role::Voice
    } else {
        Role::Channels
    };
    let devices = unsafe { enumerator()?.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)? };
    let count = unsafe { devices.GetCount()? };
    let mut out = Vec::with_capacity(count as usize);
    for index in 0..count {
        let device = unsafe { devices.Item(index)? };
        let name = unsafe {
            device
                .OpenPropertyStore(STGM_READ)?
                .GetValue(&PKEY_Device_FriendlyName)?
                .to_string()
        };
        let id = id_of(&device)?;
        out.push(Device {
            driver_effects: crate::install::has_driver_effects(role, &id),
            id,
            is_virtual: is_virtual(&name),
            name,
        });
    }
    Ok(out)
}

pub fn outputs() -> Result<Vec<Device>> {
    list(eRender)
}

pub fn inputs() -> Result<Vec<Device>> {
    list(eCapture)
}

/// Ten sam sprzęt w innym porcie USB dostaje w Windows nowy identyfikator.
/// Zwraca go, o ile stary zniknął, a pasujące urządzenie jest dokładnie jedno.
pub fn successor(id: &str) -> Option<String> {
    unsafe {
        let devices = enumerator().ok()?;
        let old = devices.GetDevice(&HSTRING::from(id)).ok()?;
        if old.GetState().ok()? != DEVICE_STATE_NOTPRESENT {
            return None;
        }
        let flow = old.cast::<IMMEndpoint>().ok()?.GetDataFlow().ok()?;
        let hardware = hardware(&old).ok()?;
        let active = devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE).ok()?;
        let mut same = (0..active.GetCount().ok()?)
            .filter_map(|index| active.Item(index).ok())
            .filter(|device| self::hardware(device).is_ok_and(|name| name == hardware));
        let found = same.next()?;
        same.next().is_none().then(|| id_of(&found).ok()).flatten()
    }
}

/// Nazwa sprzętu zapisana przy samym wyjściu. Zwykła nazwa interfejsu znika
/// z Windows razem z odłączonym urządzeniem.
const HARDWARE_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc),
    pid: 6,
};

/// Rodzaj złącza i nazwa sprzętu, bez numeru dopisanego przez Windows.
fn hardware(device: &IMMDevice) -> Result<(String, String)> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ)?;
        let kind = store.GetValue(&PKEY_Device_DeviceDesc)?.to_string();
        let name = store.GetValue(&HARDWARE_NAME)?.to_string();
        ensure!(!name.is_empty(), "urządzenie nie ma nazwy");
        Ok((kind, without_number(&name).to_owned()))
    }
}

/// Drugi egzemplarz sterownika nazywa się na przykład „2- Arctis Nova”.
fn without_number(name: &str) -> &str {
    let rest = name.trim_start_matches(|c: char| c.is_ascii_digit());
    match rest.strip_prefix('-') {
        Some(plain) if rest.len() < name.len() => plain.trim_start(),
        _ => name,
    }
}

fn is_virtual(name: &str) -> bool {
    let name = name.to_lowercase();
    ["vb-audio", "virtual", "voicemeeter", "cable"]
        .iter()
        .any(|word| name.contains(word))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Mikrofon.
    Capture,
    /// Wszystko, co programy odtwarzają na danym wyjściu.
    Loopback,
    Render,
}

pub struct Stream {
    client: IAudioClient,
    event: HANDLE,
    buffer: u32,
    /// Co ile ramek urządzenie prosi o dane.
    pub period: u32,
    capture: Option<IAudioCaptureClient>,
    render: Option<IAudioRenderClient>,
}

impl Stream {
    pub fn open(id: &str, mode: Mode) -> Result<Self> {
        let device = unsafe { enumerator()?.GetDevice(&HSTRING::from(id)) }
            .context("urządzenie jest odłączone")?;
        let (client, period) = match low_latency(&device, mode) {
            Some(opened) => opened,
            None => standard(&device, mode)?,
        };
        unsafe {
            let event = CreateEventW(None, false, false, None)?;
            client.SetEventHandle(event)?;
            let stream = Self {
                buffer: client.GetBufferSize()?,
                capture: (mode != Mode::Render)
                    .then(|| client.GetService())
                    .transpose()?,
                render: (mode == Mode::Render)
                    .then(|| client.GetService())
                    .transpose()?,
                client,
                event,
                period,
            };
            if mode == Mode::Render {
                // Pierwszy bufor ciszy, żeby start nie zaczął się od przerwy.
                stream.write(|_| {})?;
            }
            stream.client.Start()?;
            Ok(stream)
        }
    }

    /// `false`, gdy urządzenie nie odezwało się w tym czasie.
    pub fn wait(&self, timeout: Duration) -> bool {
        unsafe { WaitForSingleObject(self.event, timeout.as_millis() as u32) == WAIT_OBJECT_0 }
    }

    /// Przekazuje wszystkie zebrane paczki.
    pub fn read(&self, mut take: impl FnMut(&[Frame])) -> Result<()> {
        let Some(capture) = &self.capture else {
            bail!("strumień nie nagrywa")
        };
        const SILENCE: [Frame; 480] = [[0.0; 2]; 480];
        unsafe {
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    let mut left = frames as usize;
                    while left > 0 {
                        let part = left.min(SILENCE.len());
                        take(&SILENCE[..part]);
                        left -= part;
                    }
                } else if frames > 0 {
                    take(std::slice::from_raw_parts(
                        data.cast::<Frame>(),
                        frames as usize,
                    ));
                }
                capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }

    /// Prosi o tyle ramek, żeby w buforze leżał jeden okres. Bufor mieści
    /// dwa, ale drugi byłby tylko dodatkowym opóźnieniem.
    pub fn write(&self, fill: impl FnOnce(&mut [Frame])) -> Result<()> {
        let Some(render) = &self.render else {
            bail!("strumień nie odtwarza")
        };
        unsafe {
            let free = self.period.saturating_sub(self.client.GetCurrentPadding()?);
            if free > 0 {
                let data = render.GetBuffer(free)?.cast::<Frame>();
                let frames = std::slice::from_raw_parts_mut(data, free as usize);
                frames.fill([0.0; 2]);
                fill(frames);
                render.ReleaseBuffer(free, 0)?;
            }
        }
        Ok(())
    }

    pub fn buffer_len(&self) -> usize {
        self.buffer as usize
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            let _ = CloseHandle(self.event);
        }
    }
}

fn format() -> WAVEFORMATEXTENSIBLE {
    let block = CHANNELS * 4;
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: CHANNELS,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * block as u32,
            nBlockAlign: block,
            wBitsPerSample: 32,
            cbSize: 22,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 {
            wValidBitsPerSample: 32,
        },
        dwChannelMask: 3,
        SubFormat: KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
    }
}

/// Najkrótszy okres, jaki pozwala sterownik. Działa tylko bez zmiany formatu,
/// więc przy innym formacie urządzenia wracamy do zwykłej drogi.
fn low_latency(device: &IMMDevice, mode: Mode) -> Option<(IAudioClient, u32)> {
    if mode == Mode::Loopback {
        return None;
    }
    unsafe {
        let client: IAudioClient3 = device.Activate(CLSCTX_ALL, None).ok()?;
        let mix = client.GetMixFormat().ok()?;
        let suits = {
            let f = mix.read_unaligned();
            let (channels, rate, bits) = (f.nChannels, f.nSamplesPerSec, f.wBitsPerSample);
            channels == CHANNELS && rate == RATE && bits == 32
        };
        let opened = suits
            .then(|| {
                let (mut default, mut step, mut min, mut max) = (0, 0, 0, 0);
                client
                    .GetSharedModeEnginePeriod(mix, &mut default, &mut step, &mut min, &mut max)
                    .ok()?;
                client
                    .InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, min, mix, None)
                    .ok()?;
                Some(min)
            })
            .flatten();
        CoTaskMemFree(Some(mix.cast::<c_void>()));
        Some((client.cast().ok()?, opened?))
    }
}

fn standard(device: &IMMDevice, mode: Mode) -> Result<(IAudioClient, u32)> {
    let mut flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    if mode == Mode::Loopback {
        flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
    }
    // Nagrywanie ma zapas na wypadek, gdyby czyszczenie głosu się spóźniło.
    let duration = if mode == Mode::Render { 0 } else { 1_000_000 };
    unsafe {
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            flags,
            duration,
            0,
            &format().Format,
            None,
        )?;
        let mut period = 0;
        client.GetDevicePeriod(Some(&mut period), None)?;
        ensure!(period > 0, "urządzenie nie podało okresu");
        Ok((client, (period * RATE as i64 / 10_000_000) as u32))
    }
}

/// Role, które Windows rozdziela osobno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Zwykły dźwięk: gry, przeglądarka.
    Main,
    /// Odtwarzanie multimediów może mieć inne wyjście niż konsola.
    Multimedia,
    /// Rozmowy.
    Chat,
}

impl Role {
    fn raw(self) -> ERole {
        match self {
            Role::Main => eConsole,
            Role::Multimedia => eMultimedia,
            Role::Chat => eCommunications,
        }
    }
}

pub fn default_output(role: Role) -> Result<String> {
    let device = unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, role.raw())? };
    id_of(&device)
}

pub fn default_input(role: Role) -> Result<String> {
    let device = unsafe { enumerator()?.GetDefaultAudioEndpoint(eCapture, role.raw())? };
    id_of(&device)
}

/// Windows nie ma do tego publicznego API. Tego interfejsu używa panel dźwięku
/// i wszystkie przełączniki urządzeń od czasów Windows 7.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self) -> HRESULT;
    fn get_device_format(&self) -> HRESULT;
    fn reset_device_format(&self) -> HRESULT;
    fn set_device_format(&self) -> HRESULT;
    fn get_processing_period(&self) -> HRESULT;
    fn set_processing_period(&self) -> HRESULT;
    fn get_share_mode(&self) -> HRESULT;
    fn set_share_mode(&self) -> HRESULT;
    fn get_property_value(&self) -> HRESULT;
    fn set_property_value(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

pub fn set_default(id: &str, role: Role) -> Result<()> {
    let id = HSTRING::from(id);
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        policy
            .set_default_endpoint(PCWSTR(id.as_ptr()), role.raw())
            .ok()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_hardware_is_recognised_in_another_port() {
        let plain = "Arctis Nova Pro Wireless";
        assert_eq!(without_number("2- Arctis Nova Pro Wireless"), plain);
        assert_eq!(without_number("12-Arctis Nova Pro Wireless"), plain);
        assert_eq!(without_number(plain), plain);
        assert_eq!(without_number("7.1 Headset"), "7.1 Headset");
        assert_eq!(without_number("- Dziwna nazwa"), "- Dziwna nazwa");
    }

    #[test]
    #[ignore = "Odczyt listy urządzeń dźwiękowych tego komputera"]
    fn a_present_output_keeps_its_identifier() {
        init_thread();
        for device in outputs().unwrap() {
            assert_eq!(successor(&device.id), None, "{}", device.name);
        }
        // Na przykład: STEELNGINE_ID="{0.0.0.00000000}.{…}" stary wpis słuchawek.
        if let Ok(id) = std::env::var("STEELNGINE_ID") {
            eprintln!("{id} → {:?}", successor(&id));
        }
    }

    #[test]
    fn cables_are_told_from_real_outputs() {
        assert!(is_virtual("CABLE Input (VB-Audio Virtual Cable)"));
        assert!(is_virtual(
            "Virtual Speakers (Virtual Speakers for AudioRelay)"
        ));
        assert!(!is_virtual("Słuchawki (2 — Arctis Nova Pro Wireless)"));
        assert!(!is_virtual("Mikrofon (HyperX QuadCast 2)"));
    }
}

fn device_volume(id: &str) -> Result<IAudioEndpointVolume> {
    unsafe {
        let device = enumerator()?.GetDevice(&HSTRING::from(id))?;
        Ok(device.Activate(CLSCTX_ALL, None)?)
    }
}

/// Wycisza samo urządzenie, więc cisza dotyczy wszystkich programów.
pub fn set_mute(id: &str, muted: bool) -> Result<()> {
    unsafe { device_volume(id)?.SetMute(muted, std::ptr::null())? };
    Ok(())
}

pub fn is_muted(id: &str) -> Result<bool> {
    Ok(unsafe { device_volume(id)?.GetMute()? }.as_bool())
}

/// Okresy pracy urządzenia w ramkach: zwykły i najkrótszy dozwolony.
pub fn periods(id: &str) -> Result<String> {
    unsafe {
        let device = enumerator()?.GetDevice(&HSTRING::from(id))?;
        let client: IAudioClient3 = device.Activate(CLSCTX_ALL, None)?;
        let mix = client.GetMixFormat()?;
        let f = mix.read_unaligned();
        let (channels, rate, bits) = (f.nChannels, f.nSamplesPerSec, f.wBitsPerSample);
        let (mut default, mut step, mut min, mut max) = (0, 0, 0, 0);
        let result =
            client.GetSharedModeEnginePeriod(mix, &mut default, &mut step, &mut min, &mut max);
        CoTaskMemFree(Some(mix.cast::<c_void>()));
        result?;
        let (mut shared, mut exclusive) = (0, 0);
        client.GetDevicePeriod(Some(&mut shared), Some(&mut exclusive))?;
        Ok(format!(
            "{channels} kan. {rate} Hz {bits} b, okres {default}, najkrótszy {min}, na wyłączność {:.1} ms",
            exclusive as f32 / 10_000.0
        ))
    }
}
