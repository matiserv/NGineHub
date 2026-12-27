//! Widmo dźwięku dla efektów muzycznych, wspólne dla wszystkich marek.

use crate::oled::SPECTRUM;

/// Pasma od basów do sopranów, 0–255. Nasłuch uruchamia się przy pierwszym
/// pytaniu i sam gaśnie, gdy nikt już nie pyta. Bez dźwięku są same zera.
pub fn bands() -> Vec<u8> {
    let mut bands = Vec::new();
    bands_into(&mut bands);
    bands
}

/// Dopisuje pasma do bufora, żeby kolejne klatki nie przydzielały pamięci.
pub fn bands_into(out: &mut Vec<u8>) {
    #[cfg(windows)]
    out.extend(worker::bands());
    #[cfg(not(windows))]
    out.extend([0; SPECTRUM]);
}

/// Wyjście, którego ma słuchać ten proces, np. wybrane w mikserze marki.
/// `None` przywraca źródło wybrane w hubie albo domyślne wyjście Windows.
pub fn prefer(endpoint: Option<String>) {
    #[cfg(windows)]
    worker::prefer(endpoint);
    #[cfg(not(windows))]
    drop(endpoint);
}

#[cfg(windows)]
mod worker {
    use std::sync::{Mutex, MutexGuard};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::SPECTRUM;
    use super::analyzer::Analyzer;
    use super::loopback::{Apartment, Endpoint, Stream};

    /// Tyle po ostatnim pytaniu nasłuch jeszcze działa.
    const IDLE: Duration = Duration::from_secs(3);
    const RECHECK: Duration = Duration::from_millis(800);
    const RETRY: Duration = Duration::from_secs(1);
    /// Od tej przerwy zależy tempo opadania słupków.
    const PAUSE: Duration = Duration::from_millis(12);

    pub(super) struct State {
        asked: Option<Instant>,
        running: bool,
        preferred: Option<String>,
        bands: [u8; SPECTRUM],
    }

    impl State {
        pub(super) const fn new() -> Self {
            Self {
                asked: None,
                running: false,
                preferred: None,
                bands: [0; SPECTRUM],
            }
        }

        /// Ostatnie pasma i to, czy trzeba uruchomić wątek.
        pub(super) fn ask(&mut self, now: Instant) -> ([u8; SPECTRUM], bool) {
            self.asked = Some(now);
            let start = !std::mem::replace(&mut self.running, true);
            (self.bands, start)
        }

        /// Sprawdzenie i zgaszenie dzieją się pod jedną blokadą, więc pytanie
        /// zadane w tej samej chwili uruchomi nowy wątek.
        pub(super) fn is_wanted(&mut self, now: Instant) -> bool {
            let recent = |at: Instant| now.saturating_duration_since(at) < IDLE;
            let wanted = self.asked.is_some_and(recent);
            if !wanted {
                self.stop();
            }
            wanted
        }

        pub(super) fn hear(&mut self, bands: [f32; SPECTRUM]) {
            self.bands = bands.map(|band| (band * 255.0) as u8);
        }

        pub(super) fn stop(&mut self) {
            self.running = false;
            self.bands = [0; SPECTRUM];
        }
    }

    fn state() -> MutexGuard<'static, State> {
        static STATE: Mutex<State> = Mutex::new(State::new());
        STATE.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(super) fn bands() -> [u8; SPECTRUM] {
        let (bands, start) = state().ask(Instant::now());
        if start {
            let worker = thread::Builder::new().name("NGineHub Spectrum".into());
            if worker.spawn(run).is_err() {
                state().stop();
            }
        }
        bands
    }

    pub(super) fn prefer(endpoint: Option<String>) {
        state().preferred = endpoint;
    }

    /// Po awarii wątku następne pytanie ma prawo uruchomić nowy.
    struct Crashed;

    impl Drop for Crashed {
        fn drop(&mut self) {
            if thread::panicking() {
                state().stop();
            }
        }
    }

    /// Wybór marki, potem wybór z huba. Pusty tekst to domyślne wyjście.
    fn source() -> String {
        let preferred = state().preferred.clone();
        preferred.unwrap_or_else(crate::audio::selected)
    }

    fn run() {
        let _crashed = Crashed;
        let _apartment = Apartment::enter();
        let mut analyzer = Analyzer::new();
        // Po odpowiedzi „nie” wątek od razu kończy, bo mógł już ruszyć następny.
        loop {
            match listen(&mut analyzer) {
                Ok(End::Unwanted) => return,
                Ok(End::Moved) => {}
                Err(_) => {
                    // Odłączone słuchawki wrócą, więc próbujemy dalej.
                    state().hear([0.0; SPECTRUM]);
                    thread::sleep(RETRY);
                    if !state().is_wanted(Instant::now()) {
                        return;
                    }
                }
            }
        }
    }

    enum End {
        /// Wybrano inne wyjście albo Windows przełączył domyślne.
        Moved,
        Unwanted,
    }

    fn listen(analyzer: &mut Analyzer) -> windows::core::Result<End> {
        let endpoint = Endpoint::find(&source())?;
        let stream = Stream::open(&endpoint)?;
        let mut checked = Instant::now();
        while state().is_wanted(Instant::now()) {
            if checked.elapsed() >= RECHECK {
                checked = Instant::now();
                if Endpoint::find(&source())?.id != endpoint.id {
                    return Ok(End::Moved);
                }
            }
            let mut heard = false;
            stream.wait(Duration::from_millis(30));
            stream.read(|frames| {
                heard = true;
                analyzer.add(frames);
            })?;
            if !heard {
                // Gdy nic nie gra, Windows milczy, a widmo ma opaść.
                analyzer.add(&[[0.0; 2]; 960]);
            }
            let bands = analyzer.run();
            state().hear(bands);
            thread::sleep(PAUSE);
        }
        Ok(End::Unwanted)
    }
}

/// Podsłuch gotowego dźwięku jednego wyjścia. Niczego nie nagrywa na dysk.
#[cfg(windows)]
mod loopback {
    use std::time::Duration;

    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Media::Audio::{
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
        AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioCaptureClient, IAudioClient, IMMDevice,
        IMMDeviceEnumerator, IMMEndpoint, MMDeviceEnumerator, WAVEFORMATEX, eCapture, eMultimedia,
        eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::core::{HSTRING, Interface, Result};

    use super::analyzer::{Frame, RATE};

    const CHANNELS: u16 = 2;
    const FLOAT: u16 = 3;
    /// 100 ms zapasu, w jednostkach po 100 ns.
    const BUFFER: i64 = 1_000_000;

    /// COM i jego obiekty zostają na wątku, który je utworzył.
    pub struct Apartment(bool);

    impl Apartment {
        pub fn enter() -> Self {
            // SAFETY: każde udane wejście ma swoje wyjście w `drop`.
            Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
        }
    }

    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: jak wyżej.
                unsafe { CoUninitialize() };
            }
        }
    }

    pub struct Endpoint {
        device: IMMDevice,
        pub id: String,
    }

    impl Endpoint {
        pub fn find(id: &str) -> Result<Self> {
            // SAFETY: tekst z `GetId` zwalniamy po skopiowaniu.
            unsafe {
                let devices: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let device = if id.is_empty() {
                    devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?
                } else {
                    devices.GetDevice(&HSTRING::from(id))?
                };
                let raw = device.GetId()?;
                let id = raw.to_string();
                CoTaskMemFree(Some(raw.0.cast()));
                Ok(Self { device, id: id? })
            }
        }

        /// W hubie można wybrać też mikrofon. Ten nagrywa się bez podsłuchu.
        fn is_input(&self) -> Result<bool> {
            // SAFETY: zwykły odczyt.
            Ok(unsafe { self.device.cast::<IMMEndpoint>()?.GetDataFlow()? } == eCapture)
        }
    }

    struct Event(HANDLE);

    impl Drop for Event {
        fn drop(&mut self) {
            // SAFETY: uchwyt należy tylko do tej struktury.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    pub struct Stream {
        client: IAudioClient,
        capture: IAudioCaptureClient,
        event: Event,
    }

    impl Stream {
        pub fn open(endpoint: &Endpoint) -> Result<Self> {
            let mut flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            if !endpoint.is_input()? {
                flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
            }
            let block = CHANNELS * 4;
            let format = WAVEFORMATEX {
                wFormatTag: FLOAT,
                nChannels: CHANNELS,
                nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: RATE as u32 * u32::from(block),
                nBlockAlign: block,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            // SAFETY: format żyje do końca wywołania, a zdarzenie dłużej
            // niż strumień, bo `drop` najpierw go zatrzymuje.
            unsafe {
                let client: IAudioClient = endpoint.device.Activate(CLSCTX_ALL, None)?;
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, &format, None)?;
                let event = Event(CreateEventW(None, false, false, None)?);
                client.SetEventHandle(event.0)?;
                let capture = client.GetService()?;
                client.Start()?;
                Ok(Self {
                    client,
                    capture,
                    event,
                })
            }
        }

        pub fn wait(&self, timeout: Duration) {
            // SAFETY: uchwyt jest otwarty przez całe życie strumienia.
            unsafe { WaitForSingleObject(self.event.0, timeout.as_millis() as u32) };
        }

        /// Przekazuje wszystkie zebrane paczki.
        pub fn read(&self, mut take: impl FnMut(&[Frame])) -> Result<()> {
            const SILENCE: [Frame; 480] = [[0.0; 2]; 480];
            // SAFETY: Windows oddaje `frames` ramek w formacie, o który
            // prosiliśmy. Są ważne do `ReleaseBuffer`.
            unsafe {
                while self.capture.GetNextPacketSize()? > 0 {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                    self.capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    let count = frames as usize;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                        for start in (0..count).step_by(SILENCE.len()) {
                            take(&SILENCE[..(count - start).min(SILENCE.len())]);
                        }
                    } else if count > 0 {
                        take(std::slice::from_raw_parts(data.cast::<Frame>(), count));
                    }
                    self.capture.ReleaseBuffer(frames)?;
                }
            }
            Ok(())
        }
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            // SAFETY: strumień jest nasz i nikt inny z niego nie korzysta.
            let _ = unsafe { self.client.Stop() };
        }
    }
}

#[cfg(windows)]
mod analyzer {
    use std::sync::Arc;

    use rustfft::num_complex::Complex32;
    use rustfft::{Fft, FftPlanner};

    use super::SPECTRUM;

    /// Lewa i prawa próbka.
    pub type Frame = [f32; 2];
    pub const RATE: f32 = 48_000.0;

    const SIZE: usize = 2048;
    const LOW: f32 = 40.0;
    const HIGH: f32 = 14_000.0;
    /// Słupki mają tę samą wysokość niezależnie od głośności, z jaką słuchasz.
    /// Dopiero dźwięk cichszy niż ten próg robi się na wykresie niższy.
    const QUIETEST: f32 = -30.0;
    const SPAN: f32 = 48.0;

    pub struct Analyzer {
        fft: Arc<dyn Fft<f32>>,
        recent: Vec<f32>,
        window: Vec<f32>,
        work: Vec<Complex32>,
        shown: [f32; SPECTRUM],
        /// Najgłośniejsze pasmo z ostatnich sekund, w dB.
        top: f32,
    }

    impl Analyzer {
        pub fn new() -> Self {
            let hann = |n: usize| {
                let turn = std::f32::consts::TAU * n as f32 / SIZE as f32;
                0.5 - 0.5 * turn.cos()
            };
            Self {
                fft: FftPlanner::new().plan_fft_forward(SIZE),
                recent: vec![0.0; SIZE],
                window: (0..SIZE).map(hann).collect(),
                work: vec![Complex32::default(); SIZE],
                shown: [0.0; SPECTRUM],
                top: QUIETEST,
            }
        }

        pub fn add(&mut self, frames: &[Frame]) {
            self.recent
                .extend(frames.iter().map(|f| (f[0] + f[1]) * 0.5));
            let extra = self.recent.len() - SIZE;
            self.recent.drain(..extra);
        }

        pub fn run(&mut self) -> [f32; SPECTRUM] {
            for ((out, x), w) in self.work.iter_mut().zip(&self.recent).zip(&self.window) {
                *out = Complex32::new(x * w, 0.0);
            }
            self.fft.process(&mut self.work);
            let edge = |n: usize| LOW * (HIGH / LOW).powf(n as f32 / SPECTRUM as f32);
            let mut levels = [0f32; SPECTRUM];
            for (n, level) in levels.iter_mut().enumerate() {
                let bin = |freq: f32| (freq * SIZE as f32 / RATE).round() as usize;
                let from = bin(edge(n)).max(1);
                let to = bin(edge(n + 1)).max(from + 1).min(SIZE / 2);
                let power = self.work[from..to]
                    .iter()
                    .fold(0f32, |m, c| m.max(c.norm_sqr()));
                // Pełna skala sinusa po oknie Hanna to SIZE / 4.
                let db = 10.0 * (power / (SIZE as f32 / 4.0).powi(2)).max(1e-10).log10();
                // Muzyka ma mniej energii u góry, więc sopran podnosimy.
                let tilt = n as f32 / SPECTRUM as f32 * 18.0;
                *level = db + tilt;
            }
            // Opada o około 6 dB na sekundę: nadąża za pokrętłem, a przerwa w utworze
            // nie pompuje słupków.
            let loudest = levels.iter().copied().fold(QUIETEST, f32::max);
            self.top = loudest.max(self.top - 0.08);
            for (shown, level) in self.shown.iter_mut().zip(levels) {
                let level = ((level - self.top + SPAN) / (SPAN + 4.0)).clamp(0.0, 1.0);
                // Rośnie od razu, opada łagodnie.
                *shown = if level > *shown {
                    *shown + (level - *shown) * 0.7
                } else {
                    *shown + (level - *shown) * 0.22
                };
            }
            self.shown
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_tone_lights_its_own_band_and_silence_fades() {
            let loudest = |analyzer: &mut Analyzer, freq: f32, level: f32| {
                let tone: Vec<Frame> = (0..SIZE)
                    .map(|n| [(n as f32 * freq * std::f32::consts::TAU / RATE).sin() * level; 2])
                    .collect();
                let mut bands = [0.0; SPECTRUM];
                for _ in 0..20 {
                    analyzer.add(&tone);
                    bands = analyzer.run();
                }
                let top = (0..SPECTRUM).max_by(|a, b| bands[*a].total_cmp(&bands[*b]));
                (top.unwrap(), bands)
            };
            // Przy pokrętle skręconym prawie do zera widmo ma dalej żyć.
            let (quiet, bands) = loudest(&mut Analyzer::new(), 100.0, 0.003);
            assert!(bands[quiet] > 0.4, "{bands:?}");
            let mut analyzer = Analyzer::new();
            let (low, _) = loudest(&mut analyzer, 100.0, 0.3);
            assert_eq!(quiet, low);
            let (high, bands) = loudest(&mut analyzer, 6000.0, 0.3);
            assert!((3..8).contains(&low), "{low}");
            assert!((25..29).contains(&high), "{high}");
            assert!(bands[high] > 0.7 && bands[0] < 0.2, "{bands:?}");
            for _ in 0..60 {
                analyzer.add(&[[0.0; 2]; SIZE]);
                analyzer.run();
            }
            assert!(analyzer.shown.iter().all(|b| *b < 0.01));
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::SPECTRUM;
    use super::worker::State;
    use std::time::{Duration, Instant};

    #[test]
    fn one_worker_starts_on_demand_and_stops_when_nobody_asks() {
        let mut state = State::new();
        let start = Instant::now();
        assert!(!state.is_wanted(start));
        assert_eq!(state.ask(start), ([0; SPECTRUM], true));
        state.hear([1.0; SPECTRUM]);
        let later = start + Duration::from_secs(2);
        assert_eq!(state.ask(later), ([255; SPECTRUM], false));
        assert!(state.is_wanted(later + Duration::from_millis(2900)));
        assert!(!state.is_wanted(later + Duration::from_secs(3)));
        // Po zgaszeniu nie zostają stare słupki, a pytanie znów uruchamia.
        let again = later + Duration::from_secs(9);
        assert_eq!(state.ask(again), ([0; SPECTRUM], true));
    }
}
