//! Głos z mikrofonu. Efekt w Windows oddaje go silnikowi i odbiera czysty.
//!
//! Model AI liczy silnik, a nie proces dźwięku Windows: jego awaria uciszyłaby
//! cały komputer. Dźwięk idzie przez pamięć wspólną, która nie ma pliku na
//! dysku, więc głos nigdzie się nie zapisuje.

use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::core::{HSTRING, Result, w};

use crate::access::Access;

/// Numer zmienia się razem z układem pamięci.
pub const NAME: &str = r"Global\SteelNgine.Glos.2";
pub const RATE: u32 = 48_000;
const RING: usize = 8192;
/// Po tylu milisekundach ciszy od silnika mikrofon działa bez niego.
const SILENCE: u32 = 500;

fn installed_access() -> Result<Access> {
    let mut buffer = [0u16; 192];
    let mut size = size_of_val(&buffer) as u32;
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(crate::Role::Voice.notes()),
            w!("SID"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()?;
    }
    let sid = String::from_utf16_lossy(&buffer[..size as usize / 2]);
    Access::for_user(sid.trim_end_matches('\0'))
}

/// Pozycje liczą próbki bez końca i przewijają się razem z `u32`.
#[repr(C)]
struct Block {
    /// Kiedy ostatnio odezwał się silnik i efekt.
    engine: AtomicU32,
    effect: AtomicU32,
    /// Numer uruchomienia mikrofonu i ten, do którego dołączył silnik.
    session: AtomicU32,
    attached: AtomicU32,
    /// Odkąd silnik czyści, dokąd jest surowy głos i dokąd gotowy.
    start: AtomicU32,
    written: AtomicU32,
    done: AtomicU32,
    missed: AtomicU32,
    raw: [AtomicU32; RING],
    clean: [AtomicU32; RING],
}

fn now() -> u32 {
    unsafe { GetTickCount64() as u32 }
}

/// Czy `a` leży za `b` albo w tym samym miejscu.
fn reached(a: u32, b: u32) -> bool {
    a.wrapping_sub(b) as i32 >= 0
}

fn fresh(tick: u32) -> bool {
    // Znacznik mógł powstać tuż po naszym odczycie zegara.
    !(SILENCE..u32::MAX - SILENCE).contains(&now().wrapping_sub(tick))
}

fn cell(ring: &[AtomicU32; RING], at: u32) -> &AtomicU32 {
    &ring[at as usize % RING]
}

struct Memory {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    mapping: HANDLE,
}

// Wszystkie pola bloku są atomowe.
unsafe impl Send for Memory {}
unsafe impl Sync for Memory {}

impl Memory {
    unsafe fn map(mapping: HANDLE) -> Result<Self> {
        unsafe {
            let access = FILE_MAP_READ | FILE_MAP_WRITE;
            let view = MapViewOfFile(mapping, access, 0, 0, size_of::<Block>());
            if view.Value.is_null() {
                let error = windows::core::Error::from_thread();
                let _ = CloseHandle(mapping);
                return Err(error);
            }
            Ok(Self { view, mapping })
        }
    }

    fn create(name: &str) -> Result<Self> {
        // W testach mapowanie jest lokalne i dziedziczy prawa procesu.
        let access = if cfg!(test) && name.starts_with(r"Local\") {
            None
        } else {
            Some(installed_access()?)
        };
        let attributes = access.as_ref().map(Access::attributes);
        let name = HSTRING::from(name);
        unsafe {
            let mapping = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                attributes.as_ref().map(std::ptr::from_ref),
                PAGE_READWRITE,
                0,
                size_of::<Block>() as u32,
                &name,
            )?;
            // Tylko nowy obiekt otrzymuje podaną listę dostępu.
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(mapping);
                return Err(ERROR_ALREADY_EXISTS.to_hresult().into());
            }
            Self::map(mapping)
        }
    }

    fn open(name: &str) -> Result<Self> {
        unsafe {
            let access = (FILE_MAP_READ | FILE_MAP_WRITE).0;
            Self::map(OpenFileMappingW(access, false, &HSTRING::from(name))?)
        }
    }

    fn block(&self) -> &Block {
        // Widok ma co najmniej tyle bajtów i jest wyrównany do strony, a każdy
        // układ bitów jest poprawną wartością atomową.
        unsafe { &*self.view.Value.cast() }
    }

    fn effect_alive(&self) -> bool {
        let block = self.block();
        block.session.load(Relaxed) != 0 && fresh(block.effect.load(Relaxed))
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.mapping);
        }
    }
}

/// Strona efektu.
pub(crate) struct Exchange {
    memory: Arc<Memory>,
    session: u32,
    /// O ile próbek wychodzący głos jest za wchodzącym.
    delay: u32,
    /// 0.0: surowy mikrofon, 1.0: czysty głos.
    blend: f32,
    calm: u32,
}

impl Exchange {
    /// Pamięć raz założona zostaje do końca procesu, bo mikrofon bywa włączany
    /// i wyłączany co chwilę.
    pub fn join(name: &str) -> Option<Self> {
        static MEMORY: Mutex<Vec<(String, Arc<Memory>)>> = Mutex::new(Vec::new());
        let mut known = MEMORY.lock().ok()?;
        let memory = match known.iter().find(|(n, _)| n == name) {
            Some((_, memory)) => memory.clone(),
            None => {
                let memory = Arc::new(Memory::create(name).ok()?);
                known.push((name.into(), memory.clone()));
                memory
            }
        };
        let session = memory.block().session.fetch_add(1, AcqRel).wrapping_add(1);
        // Od tej chwili starszy strumień ustępuje nowemu.
        memory.block().effect.store(now(), Relaxed);
        Some(Self {
            memory,
            session,
            delay: 0,
            blend: 0.0,
            calm: 0,
        })
    }

    /// Oddaje porcję silnikowi i podmienia ją na gotową, wcześniejszą.
    pub fn run(&mut self, samples: &mut [f32], channels: usize) {
        if channels == 0 {
            return;
        }
        let memory = self.memory.clone();
        let block = memory.block();
        let count = (samples.len() / channels) as u32;
        if count == 0 || count as usize > RING / 8 {
            return;
        }
        if block.session.load(Relaxed) != self.session {
            // Drugi strumień tego samego mikrofonu nie może mieszać w pierwszym,
            // ale gdy tamten zamilknie, zajmuje jego miejsce.
            if fresh(block.effect.load(Relaxed)) {
                return;
            }
            self.session = block.session.fetch_add(1, AcqRel).wrapping_add(1);
        }
        let first = block.written.load(Relaxed);
        for (n, frame) in samples.chunks_exact(channels).enumerate() {
            let mono = frame.iter().sum::<f32>() / channels as f32;
            cell(&block.raw, first.wrapping_add(n as u32)).store(mono.to_bits(), Relaxed);
        }
        block.written.store(first.wrapping_add(count), Release);
        block.effect.store(now(), Relaxed);

        let present = fresh(block.engine.load(Relaxed));
        let attached = present && block.attached.load(Acquire) == self.session;
        self.delay = self.delay.max(count);
        let from = first.wrapping_sub(self.delay);
        let done = block.done.load(Acquire);
        let start = block.start.load(Relaxed);
        if attached && reached(from, start) {
            self.pace(block, done, from.wrapping_add(count), count);
        }

        let target = if present { 1.0 } else { 0.0 };
        for (n, frame) in samples.chunks_exact_mut(channels).enumerate() {
            let at = from.wrapping_add(n as u32);
            // Spóźniony kawałek to cisza, a nie surowy mikrofon: ktoś mógł się
            // wyciszyć.
            let ready = attached && reached(at, start) && !reached(at, done);
            let clean = if ready {
                f32::from_bits(cell(&block.clean, at).load(Relaxed))
            } else {
                0.0
            };
            let clean = if clean.is_finite() { clean } else { 0.0 };
            self.blend += (target - self.blend).clamp(-0.005, 0.005);
            for x in frame {
                *x = *x * (1.0 - self.blend) + clean * self.blend;
            }
        }
    }

    /// Dobiera opóźnienie do tego, jak szybko odpowiada silnik.
    fn pace(&mut self, block: &Block, done: u32, needed: u32, count: u32) {
        if !reached(done, needed) {
            block.missed.fetch_add(1, Relaxed);
            self.delay = (self.delay + count).min(RING as u32 / 2);
            self.calm = 0;
        } else if self.delay > count && reached(done, needed.wrapping_add(count)) {
            // Zapas całej porcji przez dwie sekundy: można wrócić bliżej.
            self.calm += count;
            if self.calm > RATE * 2 {
                self.delay -= count;
                self.calm = 0;
            }
        } else {
            self.calm = 0;
        }
    }
}

/// Strona silnika.
pub struct Line {
    memory: Memory,
    session: u32,
    read: u32,
}

impl Line {
    /// Udaje się dopiero, gdy ktoś choć raz włączył mikrofon.
    pub fn open(name: &str) -> Option<Self> {
        Some(Self::new(Memory::open(name).ok()?))
    }

    fn new(memory: Memory) -> Self {
        Self {
            memory,
            session: 0,
            read: 0,
        }
    }

    /// Czy mikrofon właśnie pracuje.
    pub fn is_live(&self) -> bool {
        self.memory.effect_alive()
    }

    /// Odczyt w trybie awaryjnym nie zgłasza gotowości do obróbki głosu.
    pub fn available(name: &str) -> bool {
        Memory::open(name).is_ok_and(|memory| memory.effect_alive())
    }

    /// Po restarcie Windows Audio stary uchwyt silnika może jako jedyny
    /// utrzymywać nazwę zajętą. Nowy efekt musi sam utworzyć swoją pamięć.
    pub fn refresh(slot: &mut Option<Self>, name: &str) {
        if let Some(line) = slot {
            if line.is_live() {
                return;
            }
            *slot = None;
        } else if let Ok(memory) = Memory::open(name)
            && memory.effect_alive()
        {
            *slot = Some(Self::new(memory));
        }
    }

    /// Ile razy silnik nie zdążył.
    pub fn missed(&self) -> u32 {
        self.memory.block().missed.load(Relaxed)
    }

    /// Następny kawałek surowego głosu, jeśli jest już cały. Trzeba wołać co
    /// kilka milisekund także bez wyniku: to znak życia dla efektu.
    pub fn take(&mut self, voice: &mut [f32]) -> bool {
        let block = self.memory.block();
        block.engine.store(now(), Relaxed);
        let session = block.session.load(Acquire);
        if session == 0 {
            return false;
        }
        let written = block.written.load(Acquire);
        let behind = written.wrapping_sub(self.read) as usize;
        if session != self.session || behind > RING / 2 {
            // Nowe uruchomienie albo długie zacięcie: zaczynamy od teraz.
            self.session = session;
            self.read = written;
            block.start.store(written, Relaxed);
            block.done.store(written, Release);
            block.attached.store(session, Release);
            return false;
        }
        if behind < voice.len() {
            return false;
        }
        for (n, x) in voice.iter_mut().enumerate() {
            let raw = cell(&block.raw, self.read.wrapping_add(n as u32));
            *x = f32::from_bits(raw.load(Relaxed));
            if !x.is_finite() {
                *x = 0.0;
            }
        }
        true
    }

    /// Oddaje gotowy głos w miejsce ostatnio wziętego.
    pub fn give(&mut self, voice: &[f32]) {
        let block = self.memory.block();
        for (n, x) in voice.iter().enumerate() {
            let clean = cell(&block.clean, self.read.wrapping_add(n as u32));
            clean.store(x.to_bits(), Relaxed);
        }
        self.read = self.read.wrapping_add(voice.len() as u32);
        block.done.store(self.read, Release);
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        // Mikrofon od razu wraca do działania bez nas.
        let block = self.memory.block();
        block.engine.store(now().wrapping_sub(SILENCE * 2), Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(test: &str) -> String {
        format!(r"Local\SteelNGine-test-{test}-{}", std::process::id())
    }

    fn ramp(from: u32, count: usize) -> Vec<f32> {
        let value = |n: usize| (from as usize + n) as f32 / 100_000.0;
        (0..count).flat_map(|n| [value(n); 2]).collect()
    }

    /// Silnik, który tylko odwraca znak.
    fn serve(line: &mut Line) -> usize {
        let (mut voice, mut served) = ([0.0; 480], 0);
        while line.take(&mut voice) {
            voice.iter_mut().for_each(|x| *x = -*x);
            line.give(&voice);
            served += 1;
        }
        served
    }

    #[test]
    fn stale_voice_line_releases_its_name_and_reconnects_to_new_effect() {
        let name = name("restart");
        let owner = Memory::create(&name).unwrap();
        owner.block().session.store(1, Release);
        owner.block().effect.store(now(), Relaxed);
        let mut line = None;
        Line::refresh(&mut line, &name);
        assert!(line.is_some());
        owner
            .block()
            .effect
            .store(now().wrapping_sub(2 * SILENCE), Relaxed);
        drop(owner);
        assert!(!Line::available(&name));
        assert!(Memory::create(&name).is_err());
        Line::refresh(&mut line, &name);
        assert!(line.is_none());
        // Nowy proces efektu może założyć swój kanał pod tą samą nazwą.
        let mut effect = Exchange::join(&name).unwrap();
        assert!(Line::available(&name));
        Line::refresh(&mut line, &name);
        let line = line.as_mut().unwrap();
        serve(line);
        effect.run(&mut ramp(0, 480), 2);
        assert_eq!(serve(line), 1);
    }

    #[test]
    fn voice_exchange_refuses_a_preexisting_mapping() {
        let name = name("zajeta");
        let _owner = Memory::create(&name).unwrap();
        assert!(Memory::create(&name).is_err());
    }

    #[test]
    fn voice_comes_back_one_block_later() {
        let name = name("glos");
        assert!(Line::open(&name).is_none());
        let mut effect = Exchange::join(&name).unwrap();
        let mut line = Line::open(&name).unwrap();
        serve(&mut line);
        let mut last = Vec::new();
        for block in 0..6 {
            last = ramp(block * 480, 480);
            effect.run(&mut last, 2);
            assert!(line.is_live());
            assert_eq!(serve(&mut line), 1);
        }
        // Porcja numer 5 niesie głos z porcji numer 4, już po silniku.
        let expected: Vec<f32> = ramp(4 * 480, 480).iter().map(|x| -x).collect();
        assert!(last == expected, "{:?}", &last[..4]);
        assert_eq!(line.missed(), 0);
    }

    #[test]
    fn odd_block_sizes_find_their_own_delay() {
        let name = name("rozmiary");
        let mut effect = Exchange::join(&name).unwrap();
        let mut line = Line::open(&name).unwrap();
        serve(&mut line);
        let mut position = 0;
        let mut out = Vec::new();
        for _ in 0..400 {
            let mut block = ramp(position, 128);
            effect.run(&mut block, 2);
            position += 128;
            serve(&mut line);
            out.extend(block.chunks(2).map(|f| f[0]));
        }
        // Po dostrojeniu wychodzi ciągły głos, spóźniony najwyżej o 15 ms.
        let tail = &out[out.len() - 10_000..];
        assert!(tail.windows(2).all(|w| (w[0] - w[1] - 1e-5).abs() < 2e-6));
        let late = position as f32 - tail[9999].abs() * 100_000.0;
        assert!(late < 720.0, "{late}");
        assert!(line.missed() < 8, "{}", line.missed());
    }

    #[test]
    fn microphone_works_without_the_engine() {
        let name = name("bez-silnika");
        let mut effect = Exchange::join(&name).unwrap();
        let mut block = ramp(0, 480);
        effect.run(&mut block, 2);
        assert_eq!(block, ramp(0, 480));

        // Silnik wraca, a potem znika: głos przechodzi płynnie w obie strony.
        let mut line = Line::open(&name).unwrap();
        for n in 1..5 {
            serve(&mut line);
            effect.run(&mut ramp(n * 480, 480), 2);
        }
        assert_eq!(effect.blend, 1.0);
        drop(line);
        for n in 5..7 {
            block = ramp(n * 480, 480);
            effect.run(&mut block, 2);
        }
        assert_eq!(block, ramp(6 * 480, 480));
    }

    #[test]
    fn a_late_engine_never_lets_the_raw_voice_out() {
        let name = name("spozniony");
        let mut effect = Exchange::join(&name).unwrap();
        let mut line = Line::open(&name).unwrap();
        for n in 0..5 {
            serve(&mut line);
            effect.run(&mut ramp(n * 480, 480), 2);
        }
        // Silnik żyje, ale nie zdążył z porcją.
        let mut block = vec![0.5; 960];
        effect.run(&mut block, 2);
        effect.run(&mut block, 2);
        let mut block = vec![0.5; 960];
        effect.run(&mut block, 2);
        assert!(block.iter().all(|x| *x <= 0.0), "{:?}", &block[..4]);
        assert!(line.missed() > 0);
        // Po dogonieniu gra dalej.
        for n in 0..12 {
            serve(&mut line);
            block = ramp(10_000 + n * 480, 480);
            effect.run(&mut block, 2);
        }
        assert!(block.iter().all(|x| *x < 0.0));
    }

    #[test]
    fn only_the_newest_stream_talks_to_the_engine() {
        let name = name("dwa");
        let mut old = Exchange::join(&name).unwrap();
        let mut new = Exchange::join(&name).unwrap();
        let mut line = Line::open(&name).unwrap();
        for n in 0..5 {
            serve(&mut line);
            let mut block = ramp(n * 480, 480);
            old.run(&mut block, 2);
            assert_eq!(block, ramp(n * 480, 480));
            new.run(&mut block, 2);
        }
        assert_eq!(new.blend, 1.0);

        // Nowszy zniknął, więc starszy dostaje czysty głos.
        let stale = now().wrapping_sub(SILENCE * 2);
        new.memory.block().effect.store(stale, Relaxed);
        for n in 5..10 {
            serve(&mut line);
            old.run(&mut ramp(n * 480, 480), 2);
        }
        assert_eq!(old.blend, 1.0);
    }
}
