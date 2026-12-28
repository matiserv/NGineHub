//! Obiekt COM, który ładuje `audiodg.exe`.
//!
//! Tablice metod są napisane ręcznie, bo Windows może osadzić efekt w swoim
//! obiekcie (agregacja), a makra z biblioteki `windows` tego nie umieją.

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering::*, fence};

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_NOINTERFACE, E_OUTOFMEMORY,
    E_POINTER, S_FALSE, S_OK,
};
use windows::Win32::Media::Audio::Apo::*;
use windows::Win32::Media::Audio::{WAVEFORMATEX, WAVEFORMATEXTENSIBLE};
use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemAlloc, IClassFactory, IClassFactory_Vtbl,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::{BOOL, GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, Interface, w};

use crate::chain::Chain;
use crate::share::{self, Route, Seat, Shape, Share};
use crate::voice::{self, Exchange};

/// Efekty z tej biblioteki.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Korektor strumieni w słuchawkach.
    Channels,
    /// Czysty głos w mikrofonie.
    Voice,
}

impl Role {
    pub const ALL: [Self; 2] = [Self::Channels, Self::Voice];

    pub fn class(self) -> GUID {
        GUID::from_u128(match self {
            Self::Channels => 0x7d0c5f3e_4b1a_4e0b_9a5c_53d1f27a6e41,
            Self::Voice => 0x2f6b9c84_71de_4c3a_8f05_e94ab16c7d28,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Channels => "NGineHub Audio: korektor Gry i Czatu",
            Self::Voice => "NGineHub Audio: czysty głos",
        }
    }

    /// Klucz, w którym instalator zapisał, co było tu wcześniej.
    pub fn notes(self) -> &'static str {
        match self {
            Self::Channels => r"SOFTWARE\SteelNGine\Efekt",
            Self::Voice => r"SOFTWARE\SteelNGine\Glos",
        }
    }
}

static OBJECTS: AtomicU32 = AtomicU32::new(0);

/// Skąd efekt bierze ustawienia i jaki efekt ma uruchomić przed sobą.
#[derive(Clone)]
pub struct Source {
    pub role: Role,
    pub file: PathBuf,
    /// Nazwa pamięci, przez którą idzie głos.
    pub line: String,
    pub before: Option<GUID>,
}

impl Source {
    fn installed(role: Role) -> Self {
        Self {
            role,
            file: share::path(),
            line: voice::NAME.into(),
            before: previous(role),
        }
    }
}

/// Efekt, który był w tym miejscu przed instalacją.
fn previous(role: Role) -> Option<GUID> {
    let mut text = [0u16; 64];
    let mut size = size_of_val(&text) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(role.notes()),
            w!("Poprzedni"),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    result.ok().ok()?;
    parse_guid(&String::from_utf16_lossy(
        &text[..(size as usize / 2).min(64)],
    ))
}

pub fn parse_guid(text: &str) -> Option<GUID> {
    let text = text.trim_end_matches('\0').trim();
    let text = text.strip_prefix('{')?.strip_suffix('}')?;
    let digits: String = text.chars().filter(|c| *c != '-').collect();
    (digits.len() == 32).then_some(())?;
    Some(GUID::from_u128(u128::from_str_radix(&digits, 16).ok()?))
}

/// Efekt Microsoftu, który działał tu wcześniej. Dostaje dźwięk pierwszy.
struct Child {
    apo: IAudioProcessingObject,
    rt: IAudioProcessingObjectRT,
    setup: IAudioProcessingObjectConfiguration,
}

impl Child {
    fn new(clsid: GUID, data: &[u8]) -> Option<Self> {
        unsafe {
            let apo: IAudioProcessingObject =
                CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER).ok()?;
            // Te same dane, ale z jego identyfikatorem. Wektor u64 pilnuje
            // wyrównania wskaźników w środku.
            let mut copy = vec![0u64; data.len().div_ceil(8)];
            let bytes: *mut u8 = copy.as_mut_ptr().cast();
            data.as_ptr().copy_to_nonoverlapping(bytes, data.len());
            if data.len() >= size_of::<APOInitBaseStruct>() {
                (*bytes.cast::<APOInitBaseStruct>()).clsid = clsid;
            }
            apo.Initialize(std::slice::from_raw_parts(bytes, data.len()))
                .ok()?;
            Some(Self {
                rt: apo.cast().ok()?,
                setup: apo.cast().ok()?,
                apo,
            })
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Format {
    channels: usize,
    rate: u32,
    float: bool,
}

impl Format {
    unsafe fn of(media: &IAudioMediaType) -> Option<Self> {
        unsafe {
            let raw = media.GetAudioFormat();
            if raw.is_null() {
                return None;
            }
            let wave: WAVEFORMATEX = raw.read_unaligned();
            let tag = wave.wFormatTag as u32;
            let float = tag == WAVE_FORMAT_IEEE_FLOAT
                || tag == WAVE_FORMAT_EXTENSIBLE && wave.cbSize >= 22 && {
                    let full: WAVEFORMATEXTENSIBLE =
                        raw.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned();
                    let kind = full.SubFormat;
                    kind == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
                };
            Some(Self {
                channels: wave.nChannels as usize,
                rate: wave.nSamplesPerSec,
                float: float && wave.wBitsPerSample == 32,
            })
        }
    }

    fn usable(&self) -> bool {
        self.float && (1..=64).contains(&self.channels) && self.rate >= 8000
    }
}

/// Wszystko, czego dotyka wątek dźwięku.
struct Work {
    input: Format,
    output: Format,
    job: Job,
}

enum Job {
    Channels(Box<Equalizer>),
    /// `None`, gdy nie ma pamięci wspólnej albo mikrofon nie ma 48 kHz.
    Voice(Option<Exchange>),
}

struct Equalizer {
    chain: Chain,
    channels: usize,
    seat: Option<Seat>,
    seen: Option<u32>,
    shapes: [Shape; 2],
    route: Route,
}

#[derive(Default)]
struct State {
    share: Option<Share>,
    child: Option<Child>,
    ready: bool,
    work: Option<Work>,
}

#[repr(C)]
pub struct Effect {
    inner: *const IUnknown_Vtbl,
    apo: *const IAudioProcessingObject_Vtbl,
    rt: *const IAudioProcessingObjectRT_Vtbl,
    setup: *const IAudioProcessingObjectConfiguration_Vtbl,
    effects: *const IAudioSystemEffects_Vtbl,
    refs: AtomicU32,
    /// Obiekt, który nas osadził, albo my sami.
    outer: *mut c_void,
    source: Source,
    /// Windows nie woła metod ustawiających w trakcie `APOProcess`.
    state: UnsafeCell<State>,
}

/// Który z kolei wskaźnik na tablicę metod dostał wołający.
const INNER: usize = 0;
const APO: usize = 1;
const RT: usize = 2;
const SETUP: usize = 3;
const EFFECTS: usize = 4;

unsafe fn whole<'a, const INDEX: usize>(this: *mut c_void) -> &'a Effect {
    unsafe { &*this.cast::<*const c_void>().sub(INDEX).cast::<Effect>() }
}

/// Awaria w `audiodg.exe` uciszyłaby cały komputer, więc żadna nie wychodzi.
fn guarded(body: impl FnOnce() -> HRESULT) -> HRESULT {
    catch_unwind(AssertUnwindSafe(body)).unwrap_or(E_FAIL)
}

impl Effect {
    #[allow(clippy::mut_from_ref)]
    unsafe fn state(&self) -> &mut State {
        unsafe { &mut *self.state.get() }
    }

    fn interface(&self, index: usize) -> *mut c_void {
        unsafe { (&raw const *self).cast::<*const c_void>().add(index) as *mut c_void }
    }

    /// Tworzy obiekt z jednym odwołaniem i oddaje jego własne `IUnknown`.
    fn create(outer: *mut c_void, source: Source) -> *mut c_void {
        OBJECTS.fetch_add(1, Relaxed);
        let effect = Box::into_raw(Box::new(Effect {
            inner: &INNER_VTBL,
            apo: &APO_VTBL,
            rt: &RT_VTBL,
            setup: &SETUP_VTBL,
            effects: &EFFECTS_VTBL,
            refs: AtomicU32::new(1),
            outer,
            source,
            state: UnsafeCell::default(),
        }));
        unsafe {
            if outer.is_null() {
                (*effect).outer = effect.cast();
            }
        }
        effect.cast()
    }

    unsafe fn process(
        &self,
        input: *const APO_CONNECTION_PROPERTY,
        output: *mut APO_CONNECTION_PROPERTY,
    ) {
        unsafe {
            let State {
                share, child, work, ..
            } = self.state();
            let Some(work) = work else { return };
            let (from, to) = (&*input, output);
            let frames = from.u32ValidFrameCount as usize;
            let silent = from.u32BufferFlags != BUFFER_VALID;
            let before = if silent || !work.input.usable() {
                0.0
            } else {
                let len = frames * work.input.channels;
                peak(std::slice::from_raw_parts(from.pBuffer as *const f32, len))
            };
            match child {
                Some(child) => {
                    let (inputs, mut outputs) = ([input], [output]);
                    child
                        .rt
                        .APOProcess(1, inputs.as_ptr(), 1, outputs.as_mut_ptr());
                }
                None => {
                    (*to).u32ValidFrameCount = from.u32ValidFrameCount;
                    (*to).u32BufferFlags = from.u32BufferFlags;
                    if !silent && from.pBuffer != (*to).pBuffer {
                        let (a, b) = (from.pBuffer as *const f32, (*to).pBuffer as *mut f32);
                        a.copy_to(b, frames * work.output.channels);
                    }
                }
            }
            if !work.output.usable() || (*to).u32BufferFlags == BUFFER_INVALID {
                return;
            }
            let len = (*to).u32ValidFrameCount as usize * work.output.channels;
            let samples = std::slice::from_raw_parts_mut((*to).pBuffer as *mut f32, len);
            // Zawartość cichego bufora jest nieokreślona.
            if (*to).u32BufferFlags == BUFFER_SILENT {
                samples.fill(0.0);
            }
            match &mut work.job {
                Job::Channels(equalizer) => equalizer.run(share.as_ref(), samples, before),
                Job::Voice(Some(exchange)) => exchange.run(samples, work.output.channels),
                Job::Voice(None) => {}
            }
            // Po końcu dźwięku filtry jeszcze wybrzmiewają.
            (*to).u32BufferFlags = if peak(samples) > 1e-7 {
                BUFFER_VALID
            } else {
                BUFFER_SILENT
            };
        }
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0f32, |peak, x| peak.max(x.abs()))
}

impl Equalizer {
    fn new(share: Option<&Share>, output: Format) -> Self {
        Self {
            chain: Chain::new(output.rate.max(8000) as f64),
            channels: output.channels,
            seat: share.and_then(Share::claim),
            seen: None,
            shapes: [Shape::default(); 2],
            route: Route::Unknown,
        }
    }

    fn run(&mut self, share: Option<&Share>, samples: &mut [f32], before: f32) {
        let Some(share) = share else { return };
        if self.seen != Some(share.version())
            && let Some((version, shapes)) = share.shapes()
        {
            self.seen = Some(version);
            self.shapes = shapes;
        }
        let target = match self.route {
            _ if !share.engine_present() => Shape::default(),
            Route::Game => self.shapes[0],
            Route::Chat => self.shapes[1],
            // Cudzy korektor mógłby głos nagle podgłośnić, więc lepszy żaden.
            Route::Unknown | Route::Bypass => Shape::default(),
        };
        self.chain.aim(&target);
        self.chain.run(samples, self.channels);
        if self.seat.is_none() {
            self.seat = share.claim();
        }
        if let Some(seat) = self.seat {
            match share.note(seat, [before, peak(samples)]) {
                Some(route) => self.route = route,
                None => self.seat = None,
            }
        }
    }
}

// --- IUnknown ---

unsafe extern "system" fn inner_query(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        if out.is_null() || iid.is_null() {
            return E_POINTER;
        }
        let effect = whole::<INNER>(this);
        let index = match *iid {
            IUnknown::IID => INNER,
            IAudioProcessingObject::IID => APO,
            IAudioProcessingObjectRT::IID => RT,
            IAudioProcessingObjectConfiguration::IID => SETUP,
            IAudioSystemEffects::IID => EFFECTS,
            _ => {
                *out = null_mut();
                return E_NOINTERFACE;
            }
        };
        let interface = effect.interface(index);
        *out = interface;
        let vtable = *interface.cast::<*const IUnknown_Vtbl>();
        ((*vtable).AddRef)(interface);
        S_OK
    }
}

unsafe extern "system" fn inner_add(this: *mut c_void) -> u32 {
    unsafe { whole::<INNER>(this).refs.fetch_add(1, Relaxed) + 1 }
}

unsafe extern "system" fn inner_release(this: *mut c_void) -> u32 {
    unsafe {
        let effect = whole::<INNER>(this);
        let left = effect.refs.fetch_sub(1, Release) - 1;
        if left == 0 {
            fence(Acquire);
            let _ = catch_unwind(AssertUnwindSafe(|| {
                leave(effect.state());
                drop(Box::from_raw(this.cast::<Effect>()));
            }));
            OBJECTS.fetch_sub(1, Relaxed);
        }
        left
    }
}

fn leave(state: &mut State) {
    if let (Some(share), Some(work)) = (&state.share, state.work.take())
        && let Job::Channels(eq) = work.job
        && let Some(seat) = eq.seat
    {
        share.release(seat);
    }
}

unsafe fn outer_table<const INDEX: usize>(
    this: *mut c_void,
) -> (*mut c_void, *const IUnknown_Vtbl) {
    unsafe {
        let outer = whole::<INDEX>(this).outer;
        (outer, *outer.cast::<*const IUnknown_Vtbl>())
    }
}

unsafe extern "system" fn query<const INDEX: usize>(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        let (outer, vtable) = outer_table::<INDEX>(this);
        ((*vtable).QueryInterface)(outer, iid, out)
    }
}

unsafe extern "system" fn add<const INDEX: usize>(this: *mut c_void) -> u32 {
    unsafe {
        let (outer, vtable) = outer_table::<INDEX>(this);
        ((*vtable).AddRef)(outer)
    }
}

unsafe extern "system" fn release<const INDEX: usize>(this: *mut c_void) -> u32 {
    unsafe {
        let (outer, vtable) = outer_table::<INDEX>(this);
        ((*vtable).Release)(outer)
    }
}

const fn unknown<const INDEX: usize>() -> IUnknown_Vtbl {
    IUnknown_Vtbl {
        QueryInterface: query::<INDEX>,
        AddRef: add::<INDEX>,
        Release: release::<INDEX>,
    }
}

static INNER_VTBL: IUnknown_Vtbl = IUnknown_Vtbl {
    QueryInterface: inner_query,
    AddRef: inner_add,
    Release: inner_release,
};

// --- IAudioSystemEffects ---

static EFFECTS_VTBL: IAudioSystemEffects_Vtbl = IAudioSystemEffects_Vtbl {
    base__: unknown::<EFFECTS>(),
};

// --- IAudioProcessingObject ---

static APO_VTBL: IAudioProcessingObject_Vtbl = IAudioProcessingObject_Vtbl {
    base__: unknown::<APO>(),
    Reset: reset,
    GetLatency: latency,
    GetRegistrationProperties: properties,
    Initialize: initialize,
    IsInputFormatSupported: input_supported,
    IsOutputFormatSupported: output_supported,
    GetInputChannelCount: input_channels,
};

unsafe extern "system" fn reset(this: *mut c_void) -> HRESULT {
    guarded(|| unsafe {
        match &whole::<APO>(this).state().child {
            Some(child) => child.apo.Reset().into(),
            None => S_OK,
        }
    })
}

unsafe extern "system" fn latency(this: *mut c_void, out: *mut i64) -> HRESULT {
    guarded(|| unsafe {
        if out.is_null() {
            return E_POINTER;
        }
        // Nasz korektor nie dodaje nic. Liczy się tylko efekt przed nim.
        let child = &whole::<APO>(this).state().child;
        *out = child
            .as_ref()
            .and_then(|c| c.apo.GetLatency().ok())
            .unwrap_or(0);
        S_OK
    })
}

unsafe extern "system" fn properties(
    this: *mut c_void,
    out: *mut *mut APO_REG_PROPERTIES,
) -> HRESULT {
    guarded(|| unsafe {
        if out.is_null() {
            return E_POINTER;
        }
        let memory: *mut APO_REG_PROPERTIES =
            CoTaskMemAlloc(size_of::<APO_REG_PROPERTIES>()).cast();
        *out = memory;
        if memory.is_null() {
            return E_OUTOFMEMORY;
        }
        let role = whole::<APO>(this).source.role;
        let mut name = [0u16; 256];
        for (cell, letter) in name.iter_mut().zip(role.name().encode_utf16()) {
            *cell = letter;
        }
        memory.write(APO_REG_PROPERTIES {
            clsid: role.class(),
            Flags: FLAGS,
            szFriendlyName: name,
            szCopyrightInfo: [0; 256],
            u32MajorVersion: 1,
            u32MinorVersion: 0,
            u32MinInputConnections: 1,
            u32MaxInputConnections: 1,
            u32MinOutputConnections: 1,
            u32MaxOutputConnections: 1,
            u32MaxInstances: u32::MAX,
            u32NumAPOInterfaces: 1,
            iidAPOInterfaceList: [IAudioProcessingObject::IID],
        });
        S_OK
    })
}

/// Te same co w efekcie Microsoftu, który zastępujemy: liczba kanałów na
/// wejściu i wyjściu może się różnić.
pub const FLAGS: APO_FLAG = APO_FLAG(
    APO_FLAG_INPLACE.0
        | APO_FLAG_FRAMESPERSECOND_MUST_MATCH.0
        | APO_FLAG_BITSPERSAMPLE_MUST_MATCH.0,
);

unsafe extern "system" fn initialize(this: *mut c_void, size: u32, data: *const u8) -> HRESULT {
    guarded(|| unsafe {
        let effect = whole::<APO>(this);
        let state = effect.state();
        if state.ready {
            return APOERR_ALREADY_INITIALIZED;
        }
        let data = if data.is_null() {
            &[]
        } else {
            std::slice::from_raw_parts(data, size as usize)
        };
        let before = effect
            .source
            .before
            .filter(|class| *class != effect.source.role.class());
        state.child = before.and_then(|clsid| Child::new(clsid, data));
        if effect.source.role == Role::Channels {
            state.share = Share::open(&effect.source.file);
        }
        state.ready = true;
        S_OK
    })
}

type FormatOut = *mut *mut c_void;

/// Bez efektu Microsoftu wejście i wyjście muszą być takie same.
unsafe fn supported(opposite: *mut c_void, requested: *mut c_void, out: FormatOut) -> HRESULT {
    unsafe {
        if out.is_null() || requested.is_null() {
            return E_POINTER;
        }
        *out = null_mut();
        let media = |raw: &*mut c_void| IAudioMediaType::from_raw_borrowed(raw).cloned();
        let Some(wanted) = media(&requested) else {
            return E_POINTER;
        };
        let other = media(&opposite);
        let format = Format::of(&wanted);
        let fits = match (&other, format) {
            (_, None) => false,
            (None, Some(format)) => format.usable(),
            (Some(other), Some(format)) => format.usable() && Format::of(other) == Some(format),
        };
        if fits {
            *out = wanted.into_raw();
            return S_OK;
        }
        match other.filter(|other| Format::of(other).is_some_and(|f| f.usable())) {
            Some(other) => {
                *out = other.into_raw();
                S_FALSE
            }
            None => APOERR_FORMAT_NOT_SUPPORTED,
        }
    }
}

unsafe extern "system" fn input_supported(
    this: *mut c_void,
    opposite: *mut c_void,
    requested: *mut c_void,
    out: FormatOut,
) -> HRESULT {
    guarded(|| unsafe {
        match &whole::<APO>(this).state().child {
            Some(Child { apo, .. }) => {
                (apo.vtable().IsInputFormatSupported)(apo.as_raw(), opposite, requested, out)
            }
            None => supported(opposite, requested, out),
        }
    })
}

unsafe extern "system" fn output_supported(
    this: *mut c_void,
    opposite: *mut c_void,
    requested: *mut c_void,
    out: FormatOut,
) -> HRESULT {
    guarded(|| unsafe {
        match &whole::<APO>(this).state().child {
            Some(Child { apo, .. }) => {
                (apo.vtable().IsOutputFormatSupported)(apo.as_raw(), opposite, requested, out)
            }
            None => supported(opposite, requested, out),
        }
    })
}

unsafe extern "system" fn input_channels(this: *mut c_void, out: *mut u32) -> HRESULT {
    guarded(|| unsafe {
        if out.is_null() {
            return E_POINTER;
        }
        let state = whole::<APO>(this).state();
        if let Some(Child { apo, .. }) = &state.child {
            return (apo.vtable().GetInputChannelCount)(apo.as_raw(), out);
        }
        *out = state
            .work
            .as_ref()
            .map_or(0, |work| work.input.channels as u32);
        S_OK
    })
}

// --- IAudioProcessingObjectConfiguration ---

static SETUP_VTBL: IAudioProcessingObjectConfiguration_Vtbl =
    IAudioProcessingObjectConfiguration_Vtbl {
        base__: unknown::<SETUP>(),
        LockForProcess: lock,
        UnlockForProcess: unlock,
    };

unsafe extern "system" fn lock(
    this: *mut c_void,
    input_count: u32,
    inputs: *const *const APO_CONNECTION_DESCRIPTOR,
    output_count: u32,
    outputs: *const *const APO_CONNECTION_DESCRIPTOR,
) -> HRESULT {
    guarded(|| unsafe {
        let effect = whole::<SETUP>(this);
        let state = effect.state();
        if !state.ready {
            return APOERR_NOT_INITIALIZED;
        }
        if state.work.is_some() {
            return APOERR_APO_LOCKED;
        }
        if input_count != 1 || output_count != 1 {
            return APOERR_NUM_CONNECTIONS_INVALID;
        }
        let format = |list: *const *const APO_CONNECTION_DESCRIPTOR| {
            (**list)
                .pFormat
                .as_ref()
                .and_then(|media| Format::of(media))
        };
        let (Some(input), Some(output)) = (format(inputs), format(outputs)) else {
            return APOERR_INVALID_CONNECTION_FORMAT;
        };
        if state.child.is_none() && input != output {
            return APOERR_INVALID_CONNECTION_FORMAT;
        }
        if let Some(Child { setup, .. }) = &state.child {
            let result = (setup.vtable().LockForProcess)(setup.as_raw(), 1, inputs, 1, outputs);
            if result.is_err() {
                return result;
            }
        }
        state.work = Some(Work {
            input,
            output,
            job: match effect.source.role {
                Role::Channels => {
                    Job::Channels(Box::new(Equalizer::new(state.share.as_ref(), output)))
                }
                Role::Voice => Job::Voice(
                    (output.rate == voice::RATE)
                        .then(|| Exchange::join(&effect.source.line))
                        .flatten(),
                ),
            },
        });
        S_OK
    })
}

unsafe extern "system" fn unlock(this: *mut c_void) -> HRESULT {
    guarded(|| unsafe {
        let state = whole::<SETUP>(this).state();
        if state.work.is_none() {
            return APOERR_ALREADY_UNLOCKED;
        }
        leave(state);
        match &state.child {
            Some(Child { setup, .. }) => (setup.vtable().UnlockForProcess)(setup.as_raw()),
            None => S_OK,
        }
    })
}

// --- IAudioProcessingObjectRT ---

static RT_VTBL: IAudioProcessingObjectRT_Vtbl = IAudioProcessingObjectRT_Vtbl {
    base__: unknown::<RT>(),
    APOProcess: process,
    CalcInputFrames: input_frames,
    CalcOutputFrames: output_frames,
};

unsafe extern "system" fn process(
    this: *mut c_void,
    input_count: u32,
    inputs: *const *const APO_CONNECTION_PROPERTY,
    output_count: u32,
    outputs: *mut *mut APO_CONNECTION_PROPERTY,
) {
    let _ = guarded(|| unsafe {
        if input_count == 1 && output_count == 1 {
            whole::<RT>(this).process(*inputs, *outputs);
        }
        S_OK
    });
}

unsafe extern "system" fn input_frames(this: *mut c_void, frames: u32) -> u32 {
    unsafe {
        let child = &whole::<RT>(this).state().child;
        child
            .as_ref()
            .map_or(frames, |child| child.rt.CalcInputFrames(frames))
    }
}

unsafe extern "system" fn output_frames(this: *mut c_void, frames: u32) -> u32 {
    unsafe {
        let child = &whole::<RT>(this).state().child;
        child
            .as_ref()
            .map_or(frames, |child| child.rt.CalcOutputFrames(frames))
    }
}

// --- fabryka i wejścia biblioteki ---

static FACTORY_VTBL: IClassFactory_Vtbl = IClassFactory_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: factory_query,
        AddRef: factory_count,
        Release: factory_count,
    },
    CreateInstance: factory_create,
    LockServer: factory_lock,
};

/// Fabryka nie ma stanu, więc wystarczy po jednej, wiecznej, na każdy efekt.
#[repr(C)]
struct Factory {
    table: &'static IClassFactory_Vtbl,
    role: Role,
}

static FACTORIES: [Factory; 2] = [
    Factory {
        table: &FACTORY_VTBL,
        role: Role::Channels,
    },
    Factory {
        table: &FACTORY_VTBL,
        role: Role::Voice,
    },
];

unsafe extern "system" fn factory_query(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        if out.is_null() || iid.is_null() {
            return E_POINTER;
        }
        let known = matches!(*iid, IUnknown::IID | IClassFactory::IID);
        *out = if known { this } else { null_mut() };
        if known { S_OK } else { E_NOINTERFACE }
    }
}

unsafe extern "system" fn factory_count(_this: *mut c_void) -> u32 {
    1
}

unsafe extern "system" fn factory_create(
    this: *mut c_void,
    outer: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        let role = (*this.cast::<Factory>()).role;
        make(outer, Source::installed(role), iid, out)
    }
}

/// Tworzy efekt. Osobno od fabryki, żeby testy mogły podać własny plik.
///
/// # Safety
/// Wskaźniki muszą spełniać umowę `IClassFactory::CreateInstance`.
pub unsafe fn make(
    outer: *mut c_void,
    source: Source,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    guarded(|| unsafe {
        if out.is_null() || iid.is_null() {
            return E_POINTER;
        }
        *out = null_mut();
        if !outer.is_null() && *iid != IUnknown::IID {
            return CLASS_E_NOAGGREGATION;
        }
        let object = Effect::create(outer, source);
        let result = inner_query(object, iid, out);
        inner_release(object);
        result
    })
}

unsafe extern "system" fn factory_lock(_this: *mut c_void, lock: BOOL) -> HRESULT {
    if lock.as_bool() {
        OBJECTS.fetch_add(1, Relaxed);
    } else {
        OBJECTS.fetch_sub(1, Relaxed);
    }
    S_OK
}

/// # Safety
/// Woła to system COM.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        let wanted = |factory: &&Factory| !clsid.is_null() && factory.role.class() == *clsid;
        let Some(factory) = FACTORIES.iter().find(wanted) else {
            return CLASS_E_CLASSNOTAVAILABLE;
        };
        factory_query((&raw const *factory).cast_mut().cast(), iid, out)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJECTS.load(Relaxed) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::share::tests::TestFile;
    use std::time::Instant;
    use steelngine_core::config::{Band, BandKind};
    use windows::Win32::Media::Audio::Apo::IAudioMediaType_Impl;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::core::{Ref, Result, implement};

    /// Efekt Microsoftu, który siedzi w większości słuchawek.
    const WM_LFX: GUID = GUID::from_u128(0xc9453e73_8c5c_4463_9984_af8bab2f5447);
    const FRAMES: usize = 480;

    #[implement(IAudioMediaType)]
    struct Media(WAVEFORMATEXTENSIBLE);

    impl IAudioMediaType_Impl for Media_Impl {
        fn IsCompressedFormat(&self) -> Result<BOOL> {
            Ok(false.into())
        }
        fn IsEqual(&self, other: Ref<IAudioMediaType>) -> Result<u32> {
            let same = unsafe { Format::of(other.ok()?) } == unsafe { Format::of(&media(2)) };
            Ok(if same { 0xf } else { 0 })
        }
        fn GetAudioFormat(&self) -> *mut WAVEFORMATEX {
            (&raw const self.0).cast_mut().cast()
        }
        fn GetUncompressedAudioFormat(&self, out: *mut UNCOMPRESSEDAUDIOFORMAT) -> Result<()> {
            let wave = self.0.Format;
            unsafe {
                *out = UNCOMPRESSEDAUDIOFORMAT {
                    guidFormatType: KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
                    dwSamplesPerFrame: wave.nChannels as u32,
                    dwBytesPerSampleContainer: 4,
                    dwValidBitsPerSample: 32,
                    fFramesPerSecond: wave.nSamplesPerSec as f32,
                    dwChannelMask: self.0.dwChannelMask,
                };
            }
            Ok(())
        }
    }

    fn media(channels: u16) -> IAudioMediaType {
        let mut full = WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
                nChannels: channels,
                nSamplesPerSec: 48_000,
                nAvgBytesPerSec: 48_000 * 4 * channels as u32,
                nBlockAlign: 4 * channels,
                wBitsPerSample: 32,
                cbSize: 22,
            },
            dwChannelMask: if channels == 2 { 3 } else { 0x3f },
            SubFormat: KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
            ..Default::default()
        };
        full.Samples.wValidBitsPerSample = 32;
        Media(full).into()
    }

    struct Running {
        apo: IAudioProcessingObject,
        rt: IAudioProcessingObjectRT,
        setup: IAudioProcessingObjectConfiguration,
        input: Vec<f32>,
        output: Vec<f32>,
    }

    impl Running {
        fn start(source: Source) -> Self {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let mut raw = null_mut();
                let class = source.role.class();
                make(null_mut(), source, &IAudioProcessingObject::IID, &mut raw).unwrap();
                let apo = IAudioProcessingObject::from_raw(raw);
                let init = APOInitSystemEffects {
                    APOInit: APOInitBaseStruct {
                        cbSize: size_of::<APOInitSystemEffects>() as u32,
                        clsid: class,
                    },
                    ..Default::default()
                };
                let bytes = std::slice::from_raw_parts(
                    (&raw const init).cast::<u8>(),
                    size_of::<APOInitSystemEffects>(),
                );
                apo.Initialize(bytes).unwrap();
                let format = media(2);
                assert!(apo.IsInputFormatSupported(None, &format).is_ok());
                let setup: IAudioProcessingObjectConfiguration = apo.cast().unwrap();
                let mut running = Self {
                    rt: apo.cast().unwrap(),
                    apo,
                    setup,
                    input: vec![0.0; FRAMES * 2],
                    output: vec![0.0; FRAMES * 2],
                };
                let describe = |buffer: *mut f32| APO_CONNECTION_DESCRIPTOR {
                    Type: APO_CONNECTION_BUFFER_TYPE_EXTERNAL,
                    pBuffer: buffer as usize,
                    u32MaxFrameCount: FRAMES as u32,
                    pFormat: std::mem::ManuallyDrop::new(Some(format.clone())),
                    u32Signature: u32::from_le_bytes(*b"CDPA"),
                };
                let input = describe(running.input.as_mut_ptr());
                let output = describe(running.output.as_mut_ptr());
                running
                    .setup
                    .LockForProcess(&[&raw const input], &[&raw const output])
                    .unwrap();
                running
            }
        }

        fn block(&mut self, make: impl Fn(usize) -> f32) -> &[f32] {
            for (index, x) in self.input.iter_mut().enumerate() {
                *x = make(index / 2);
            }
            let property = |buffer: *mut f32| APO_CONNECTION_PROPERTY {
                pBuffer: buffer as usize,
                u32ValidFrameCount: FRAMES as u32,
                u32BufferFlags: BUFFER_VALID,
                u32Signature: u32::from_le_bytes(*b"PCPA"),
            };
            let input = property(self.input.as_mut_ptr());
            let mut output = property(self.output.as_mut_ptr());
            unsafe {
                self.rt
                    .APOProcess(1, &(&raw const input), 1, &mut (&raw mut output));
            }
            assert_eq!(output.u32ValidFrameCount, FRAMES as u32);
            &self.output
        }

        fn stop(self) {
            unsafe {
                self.setup.UnlockForProcess().unwrap();
                assert!(self.setup.UnlockForProcess().is_err());
            }
        }
    }

    fn louder(gain: f32) -> Shape {
        Shape {
            gain,
            ..Shape::default()
        }
    }

    fn source(file: &TestFile, before: Option<GUID>) -> Source {
        Source {
            role: Role::Channels,
            file: file.0.clone(),
            line: String::new(),
            before,
        }
    }

    #[test]
    fn game_and_chat_get_their_own_equalizers() {
        for before in [None, Some(WM_LFX)] {
            let file = TestFile::new(if before.is_some() { "z-ms" } else { "bez-ms" });
            let engine = Share::open(&file.0).unwrap();
            engine.set_shapes(&louder(0.5), &louder(2.0));
            engine.engine_is_alive();
            let mut stream = Running::start(source(&file, before));
            assert_eq!(unsafe { stream.apo.GetLatency() }.unwrap(), 0);
            let last = |out: &[f32]| out[out.len() - 1];

            // Dopóki nie wiadomo, czyj to strumień, nic się z nim nie dzieje.
            assert_eq!(last(stream.block(|_| 0.1)), 0.1);
            let seen: Vec<_> = engine.streams().collect();
            assert_eq!(seen.len(), 1);
            engine.set_route(&seen[0], Route::Game);
            for _ in 0..3 {
                stream.block(|_| 0.1);
            }
            assert!((last(stream.block(|_| 0.1)) - 0.05).abs() < 1e-4);
            let seen: Vec<_> = engine.streams().collect();
            let peaks = engine.peaks(seen[0].slot, seen[0].count - 1);
            assert!((peaks[0] - 0.1).abs() < 1e-6 && (peaks[1] - 0.05).abs() < 1e-3);

            engine.set_route(&seen[0], Route::Chat);
            for _ in 0..3 {
                stream.block(|_| 0.1);
            }
            assert!((last(stream.block(|_| 0.1)) - 0.2).abs() < 1e-4);

            // Bez silnika dźwięk przechodzi nietknięty.
            engine.engine_leaves();
            stream.block(|_| 0.1);
            stream.block(|_| 0.1);
            assert!(stream.block(|_| 0.1).iter().all(|x| *x == 0.1));
            stream.stop();
            assert_eq!(engine.streams().count(), 0);
        }
    }

    #[test]
    fn microsoft_effect_really_runs_inside() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let file = TestFile::new("wnetrze");
        let stream = Running::start(source(&file, Some(WM_LFX)));
        let effect: *mut c_void = stream.apo.as_raw();
        assert!(unsafe { whole::<APO>(effect).state() }.child.is_some());
        stream.stop();
    }

    #[test]
    fn works_without_the_shared_file() {
        let nowhere = Source {
            role: Role::Channels,
            line: String::new(),
            file: "C:/nie/ma/takiego.bin".into(),
            before: None,
        };
        let mut stream = Running::start(nowhere);
        assert!(
            stream
                .block(|i| i as f32 * 1e-3)
                .iter()
                .skip(2)
                .any(|x| *x > 0.4)
        );
        stream.stop();
    }

    #[test]
    fn microphone_hands_the_voice_to_the_engine() {
        let line = format!(r"Local\SteelNGine-test-apo-{}", std::process::id());
        let mut mic = Running::start(Source {
            role: Role::Voice,
            file: PathBuf::new(),
            line: line.clone(),
            before: Some(WM_LFX),
        });
        assert!(mic.block(|_| 0.25).iter().all(|x| *x == 0.25));
        let mut engine = voice::Line::open(&line).unwrap();
        let mut voice = [0.0; FRAMES];
        let mut last = Vec::new();
        for _ in 0..6 {
            while engine.take(&mut voice) {
                engine.give(&voice.map(|x| x * 0.5));
            }
            last = mic.block(|_| 0.25).to_vec();
        }
        assert!(last.iter().all(|x| *x == 0.125));
        drop(engine);
        mic.block(|_| 0.25);
        assert!(mic.block(|_| 0.25).iter().all(|x| *x == 0.25));
        mic.stop();
    }

    #[test]
    fn com_rules_are_kept() {
        unsafe {
            let mut raw = null_mut();
            DllGetClassObject(&Role::Channels.class(), &IClassFactory::IID, &mut raw).unwrap();
            let factory = IClassFactory::from_raw(raw);
            assert!(DllGetClassObject(&WM_LFX, &IClassFactory::IID, &mut raw).is_err());
            let one: IAudioSystemEffects = factory.CreateInstance(None).unwrap();
            let rt: IAudioProcessingObjectRT = one.cast().unwrap();
            let (a, b): (IUnknown, IUnknown) = (one.cast().unwrap(), rt.cast().unwrap());
            assert_eq!(a, b);
            assert!(one.cast::<IClassFactory>().is_err());

            // Osadzony efekt oddaje tożsamość obiektu, który go osadził.
            let outer: IUnknown = media(2).cast().unwrap();
            let mut inner = null_mut();
            let file = TestFile::new("agregacja");
            let source = source(&file, None);
            make(outer.as_raw(), source, &IUnknown::IID, &mut inner).unwrap();
            let inner = IUnknown::from_raw(inner);
            let apo: IAudioProcessingObject = inner.cast().unwrap();
            assert_eq!(apo.cast::<IUnknown>().unwrap(), outer);
            drop(apo);
        }
    }

    #[test]
    fn one_block_costs_almost_nothing() {
        let file = TestFile::new("czas");
        let engine = Share::open(&file.0).unwrap();
        let mut full = louder(0.9);
        for (index, band) in full.bands.iter_mut().enumerate() {
            *band = Band {
                on: true,
                kind: BandKind::Peak,
                freq: 40.0 * 2f32.powi(index as i32),
                gain: 3.0,
                q: 1.0,
            };
        }
        engine.set_shapes(&full, &full);
        let mut stream = Running::start(source(&file, None));
        let mut worst = 0f64;
        let start = Instant::now();
        for _ in 0..2000 {
            engine.engine_is_alive();
            let one = Instant::now();
            stream.block(|i| (i as f32 * 0.05).sin() * 0.3);
            worst = worst.max(one.elapsed().as_secs_f64() * 1000.0);
        }
        let mean = start.elapsed().as_secs_f64() * 1000.0 / 2000.0;
        println!("10 pasm, 10 ms dźwięku: średnio {mean:.3} ms, najgorzej {worst:.3} ms");
        assert!(mean < 1.0);
        stream.stop();
    }
}
