//! Zmniejszanie obrazu na karcie graficznej i odbiór wyniku bez czekania.
//! Kartę obciąża jedna kopia i kilka mipmap, procesor dostaje obrazek
//! najwyżej kilka razy większy od klatki 64 × 36.
use super::color::{Pixels, Reducer, Turn};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{E_NOINTERFACE, FreeLibrary, HANDLE, HMODULE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_UNSUPPORTED, DXGI_ERROR_WAIT_TIMEOUT, DXGI_ERROR_WAS_STILL_DRAWING, IDXGIAdapter,
    IDXGIDevice2,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{HRESULT, Interface, Result, s, w};

/// Punkt mipmapy rzadko trafia w całości w jeden punkt klatki, więc ostre
/// granice się rozlewają. Przy dwa razy gęstszej mipmapie o połowę mniej,
/// a procesor liczy wtedy o około 0,1 ms dłużej.
const FINER: usize = 2;
/// Tyle obrazów może naraz czekać na zajętą kartę.
const SLOTS: usize = 3;
/// Gra ma pierwszeństwo. Zwykły program ma 0.
const LOW_PRIORITY: i32 = -1;
/// Przy pełnym obciążeniu niski priorytet mógłby zatrzymać światła na dobre.
const STARVED: Duration = Duration::from_millis(150);
/// Karta nie robi postępu nawet po przywróceniu zwykłego priorytetu.
const STALLED: Duration = Duration::from_secs(2);

type CreateDevice = unsafe extern "system" fn(
    *mut c_void,
    D3D_DRIVER_TYPE,
    HMODULE,
    D3D11_CREATE_DEVICE_FLAG,
    *const D3D_FEATURE_LEVEL,
    u32,
    u32,
    *mut Option<ID3D11Device>,
    *mut D3D_FEATURE_LEVEL,
    *mut Option<ID3D11DeviceContext>,
) -> HRESULT;

/// Po błędzie wolno spróbować ponownie, po sukcesie korzystają z niego
/// wszystkie następne sesje, także z innych wątków.
fn cached<T: Copy>(slot: &Mutex<Option<T>>, load: impl FnOnce() -> Result<T>) -> Result<T> {
    let mut value = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(known) = *value {
        return Ok(known);
    }
    let known = load()?;
    *value = Some(known);
    Ok(known)
}

/// Większość silników nigdy nie czyta ekranu, więc D3D wczytujemy dopiero tutaj.
fn create_device() -> Result<CreateDevice> {
    static ENTRY: Mutex<Option<CreateDevice>> = Mutex::new(None);
    // SAFETY: biblioteka systemowa zostaje wczytana do końca procesu, a typ
    // odpowiada deklaracji `D3D11CreateDevice`.
    cached(&ENTRY, || unsafe {
        let module = LoadLibraryExW(w!("d3d11.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let Some(entry) = GetProcAddress(module, s!("D3D11CreateDevice")) else {
            let error = windows::core::Error::from_thread();
            let _ = FreeLibrary(module);
            return Err(error);
        };
        Ok(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            CreateDevice,
        >(entry))
    })
}

pub(super) struct Card {
    pub device: ID3D11Device,
    context: ID3D11DeviceContext,
    queue: IDXGIDevice2,
    is_hurried: bool,
}

impl Card {
    /// Powielać pulpit może tylko karta, do której podłączono monitor.
    pub fn open(adapter: &IDXGIAdapter) -> Result<Self> {
        Self::create(adapter.as_raw(), D3D_DRIVER_TYPE_UNKNOWN)
    }

    /// Programowa karta z Windows, taka sama na każdym komputerze.
    #[cfg(test)]
    pub fn software() -> Result<Self> {
        Self::create(std::ptr::null_mut(), D3D_DRIVER_TYPE_WARP)
    }

    fn create(adapter: *mut c_void, driver: D3D_DRIVER_TYPE) -> Result<Self> {
        let levels = [
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_10_0,
        ];
        let (mut device, mut context) = (None, None);
        // SAFETY: wszystkie wskaźniki żyją do końca wywołania.
        unsafe {
            create_device()?(
                adapter,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                levels.as_ptr(),
                levels.len() as u32,
                D3D11_SDK_VERSION,
                &mut device,
                std::ptr::null_mut(),
                &mut context,
            )
            .ok()?;
        }
        let device: ID3D11Device = device.ok_or(E_NOINTERFACE)?;
        let queue: IDXGIDevice2 = device.cast()?;
        // SAFETY: zwykłe ustawienie. Niższy priorytet nie wymaga uprawnień,
        // a po odmowie zostaje zwykły.
        let _ = unsafe { queue.SetGPUThreadPriority(LOW_PRIORITY) };
        Ok(Self {
            device,
            context: context.ok_or(E_NOINTERFACE)?,
            queue,
            is_hurried: false,
        })
    }

    fn hurry(&mut self) {
        if !std::mem::replace(&mut self.is_hurried, true) {
            // SAFETY: jak przy tworzeniu.
            let _ = unsafe { self.queue.SetGPUThreadPriority(0) };
        }
    }

    #[cfg(test)]
    pub fn priority(&self) -> i32 {
        // SAFETY: zwykły odczyt.
        unsafe { self.queue.GetGPUThreadPriority() }.unwrap()
    }

    pub fn texture(&self, shape: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D> {
        let mut texture = None;
        // SAFETY: opis i miejsce na wynik żyją do końca wywołania.
        unsafe {
            self.device
                .CreateTexture2D(shape, None, Some(&mut texture))?
        };
        texture.ok_or_else(|| E_NOINTERFACE.into())
    }
}

/// DXGI może jeszcze ustawić zdarzenie po zamknięciu sesji. Na cały proces
/// wystarczą trzy sygnały, bez zamykania uchwytu, na który czeka karta.
/// Spóźniony sygnał co najwyżej przyspieszy próbę Map bez czekania.
#[derive(Clone, Copy)]
struct Wake(HANDLE);

// SAFETY: uchwyt zdarzenia jest ważny w całym procesie do jego końca.
unsafe impl Send for Wake {}

/// Miejsce na jeden mały obraz i zdarzenie, które karta ustawia po skończeniu.
struct Slot {
    texture: ID3D11Texture2D,
    done: HANDLE,
    is_done: bool,
    sent: Instant,
}

impl Slot {
    fn new(index: usize, texture: ID3D11Texture2D) -> Result<Self> {
        static WAKE: [Mutex<Option<Wake>>; SLOTS] = [const { Mutex::new(None) }; SLOTS];
        let done = cached(&WAKE[index], || {
            // SAFETY: nienazwane zdarzenie bez niestandardowego opisu praw.
            unsafe { CreateEventW(None, false, false, None) }.map(Wake)
        })?;
        Ok(Self {
            texture,
            done: done.0,
            is_done: true,
            sent: Instant::now(),
        })
    }

    fn wait(&mut self, patience: Duration) -> bool {
        // SAFETY: uchwyt jest otwarty przez całe życie struktury.
        self.is_done = self.is_done
            || unsafe { WaitForSingleObject(self.done, patience.as_millis() as u32) }
                == WAIT_OBJECT_0;
        self.is_done
    }
}

/// Rozmiar i format obrazu z pulpitu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shape {
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
    pub turn: Turn,
}

impl Shape {
    pub fn of(picture: &ID3D11Texture2D, turn: Turn) -> Result<Self> {
        let mut info = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: opis żyje do końca wywołania.
        unsafe { picture.GetDesc(&mut info) };
        Ok(Self {
            width: info.Width,
            height: info.Height,
            pixels: match info.Format {
                DXGI_FORMAT_B8G8R8A8_UNORM => Pixels::Bgra8,
                DXGI_FORMAT_R16G16B16A16_FLOAT => Pixels::Half,
                _ => return Err(DXGI_ERROR_UNSUPPORTED.into()),
            },
            turn,
        })
    }

    /// Ostatnia mipmapa, która ma jeszcze co najmniej `FINER` razy tyle punktów
    /// co klatka.
    pub fn level(&self) -> u32 {
        let (width, height) = self.turn.target();
        let is_enough = |level: &u32| {
            (self.width >> level) as usize >= width * FINER
                && (self.height >> level) as usize >= height * FINER
        };
        (0..16).take_while(is_enough).last().unwrap_or(0)
    }
}

pub(super) struct Shrinker {
    pub shape: Shape,
    level: u32,
    /// Kopia pulpitu razem z mipmapami.
    full: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    slots: Vec<Slot>,
    /// Miejsca wysłane do karty, od najstarszego.
    busy: VecDeque<usize>,
    small: (usize, usize),
    reducer: Reducer,
}

impl Shrinker {
    pub fn new(card: &Card, shape: Shape) -> Result<Self> {
        let level = shape.level();
        // Widok sRGB sprawia, że karta uśrednia światło, a nie zapisane liczby.
        let (stored, seen) = match shape.pixels {
            Pixels::Bgra8 => (
                DXGI_FORMAT_B8G8R8A8_TYPELESS,
                DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
            ),
            Pixels::Half => (
                DXGI_FORMAT_R16G16B16A16_FLOAT,
                DXGI_FORMAT_R16G16B16A16_FLOAT,
            ),
        };
        let one = DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        };
        let full = card.texture(&D3D11_TEXTURE2D_DESC {
            Width: shape.width,
            Height: shape.height,
            MipLevels: level + 1,
            ArraySize: 1,
            Format: stored,
            SampleDesc: one,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        })?;
        let look = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: seen,
            ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: level + 1,
                },
            },
        };
        let mut view = None;
        // SAFETY: opis i miejsce na wynik żyją do końca wywołania.
        unsafe {
            card.device
                .CreateShaderResourceView(&full, Some(&look), Some(&mut view))?
        };
        let (width, height) = (shape.width >> level, shape.height >> level);
        let small = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: stored,
            SampleDesc: one,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let small_size = (width as usize, height as usize);
        Ok(Self {
            shape,
            level,
            full,
            view: view.ok_or(E_NOINTERFACE)?,
            slots: (0..SLOTS)
                .map(|index| Slot::new(index, card.texture(&small)?))
                .collect::<Result<_>>()?,
            busy: VecDeque::with_capacity(SLOTS),
            small: small_size,
            reducer: Reducer::new(shape.pixels, small_size.0, small_size.1, shape.turn),
        })
    }

    pub fn is_busy(&self) -> bool {
        !self.busy.is_empty()
    }

    pub fn has_room(&self) -> bool {
        self.busy.len() < SLOTS
    }

    /// Zleca pracę i od razu wraca. Po powrocie `picture` można oddać.
    pub fn send(&mut self, card: &Card, picture: &ID3D11Texture2D) -> Result<()> {
        let Some(free) = (0..SLOTS).find(|slot| !self.busy.contains(slot)) else {
            return Ok(());
        };
        let slot = &mut self.slots[free];
        // SAFETY: tekstury mają zgodne formaty i rozmiary z `new`, a zdarzenie
        // żyje tak długo jak miejsce.
        unsafe {
            let context = &card.context;
            context.CopySubresourceRegion(&self.full, 0, 0, 0, 0, picture, 0, None);
            context.GenerateMips(&self.view);
            context.CopySubresourceRegion(&slot.texture, 0, 0, 0, 0, &self.full, self.level, None);
            card.queue.EnqueueSetEvent(slot.done)?;
        }
        slot.is_done = false;
        slot.sent = Instant::now();
        self.busy.push_back(free);
        Ok(())
    }

    /// Najnowszy gotowy obraz. Czekanie śpi na zdarzeniu i nie zajmuje karty.
    pub fn collect(
        &mut self,
        card: &mut Card,
        patience: Duration,
        white: f32,
    ) -> Result<Option<Vec<u8>>> {
        let mut newest = None;
        let mut patience = patience;
        while let Some(picture) = self.collect_oldest(card, patience, white)? {
            newest = Some(picture);
            patience = Duration::ZERO;
        }
        Ok(newest)
    }

    fn collect_oldest(
        &mut self,
        card: &mut Card,
        patience: Duration,
        white: f32,
    ) -> Result<Option<Vec<u8>>> {
        let Some(&oldest) = self.busy.front() else {
            return Ok(None);
        };
        let slot = &mut self.slots[oldest];
        // Zdarzenie jest tylko zachętą do próby. Gotowość konkretnej
        // tekstury zawsze rozstrzyga Map, także po utracie sygnału.
        let signalled = slot.wait(patience);
        let sent = slot.sent;
        let Some(picture) = self.read_done(card, oldest, white, signalled)? else {
            if sent.elapsed() >= STALLED {
                // SAFETY: karta należy do bieżącej sesji.
                unsafe { card.device.GetDeviceRemovedReason()? };
                return Err(DXGI_ERROR_WAIT_TIMEOUT.into());
            }
            if sent.elapsed() >= STARVED {
                card.hurry();
            }
            return Ok(None);
        };
        self.busy.pop_front();
        Ok(Some(picture))
    }

    /// Zdarzenie wyprzedza sterownik: pierwsze `Map` zwykle jeszcze odmawia
    /// i dopiero odświeża jego stan, a drugie się udaje.
    fn read_done(
        &mut self,
        card: &Card,
        slot: usize,
        white: f32,
        signalled: bool,
    ) -> Result<Option<Vec<u8>>> {
        let pauses: &[u64] = if signalled { &[0, 0, 1] } else { &[0] };
        for &pause in pauses {
            if pause > 0 {
                std::thread::sleep(Duration::from_millis(pause));
            }
            match self.read(card, slot, white) {
                Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => {}
                picture => return picture.map(Some),
            }
        }
        Ok(None)
    }

    fn read(&mut self, card: &Card, slot: usize, white: f32) -> Result<Vec<u8>> {
        let texture = &self.slots[slot].texture;
        let (width, height) = self.small;
        let mut memory = D3D11_MAPPED_SUBRESOURCE::default();
        let no_wait = D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32;
        // SAFETY: po udanym `Map` pamięć ma `height` wierszy co `RowPitch`
        // bajtów i jest ważna do `Unmap`.
        unsafe {
            card.context
                .Map(texture, 0, D3D11_MAP_READ, no_wait, Some(&mut memory))?;
            let pitch = memory.RowPitch as usize;
            let length = pitch * (height - 1) + width * self.shape.pixels.size();
            let bytes = std::slice::from_raw_parts(memory.pData.cast::<u8>(), length);
            let picture = self.reducer.run(bytes, pitch, white);
            card.context.Unmap(texture, 0);
            Ok(picture)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_three_slots_keep_their_own_picture_across_batches() {
        let mut card = Card::software().unwrap();
        let texture = card
            .texture(&D3D11_TEXTURE2D_DESC {
                Width: 128,
                Height: 72,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            })
            .unwrap();
        let shape = Shape::of(&texture, Turn::None).unwrap();
        let mut queue = Shrinker::new(&card, shape).unwrap();
        for batch in [[17u8, 92, 161], [45, 122, 205]] {
            for value in batch {
                let bytes = vec![value; 128 * 72 * 4];
                // SAFETY: 72 wiersze po 128 pikseli po 4 bajty.
                unsafe {
                    card.context.UpdateSubresource(
                        &texture,
                        0,
                        None,
                        bytes.as_ptr().cast(),
                        128 * 4,
                        0,
                    )
                };
                queue.send(&card, &texture).unwrap();
            }
            assert!(!queue.has_room());
            for value in batch {
                let end = Instant::now() + Duration::from_secs(5);
                let picture = loop {
                    if let Some(done) = queue
                        .collect_oldest(&mut card, Duration::from_millis(10), 1.)
                        .unwrap()
                    {
                        break done;
                    }
                    assert!(Instant::now() < end);
                };
                assert!(
                    picture
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|pixel| pixel[..3].iter().all(|&x| x.abs_diff(value) <= 1))
                );
            }
            assert!(!queue.is_busy());
        }
    }

    #[test]
    fn a_successful_library_lookup_is_shared_across_retries() {
        let symbol = Mutex::new(None);
        let calls = std::sync::atomic::AtomicU32::new(0);
        let load = || {
            if calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                Err(E_NOINTERFACE.into())
            } else {
                Ok(42)
            }
        };
        assert!(cached(&symbol, load).is_err());
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..100 {
                        assert_eq!(cached(&symbol, load).unwrap(), 42);
                    }
                });
            }
        });
        assert_eq!(calls.into_inner(), 2);
    }
}
