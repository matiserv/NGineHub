//! Powielanie pulpitu przez DXGI. Windows oddaje gotowy obraz w pamięci karty,
//! więc nikt nie czeka na jego przesłanie przez procesor.
use super::color::{Pixels, Turn};
use super::gpu::{Card, Shape, Shrinker};
use super::monitor;
use crate::desk::media::ImageFrame;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::core::{Error, Interface, Result};

/// Tak często sprawdzamy to, o czym powielanie samo nie powie: inny główny
/// monitor i suwak jasności SDR w ustawieniach Windows.
const RECHECK: Duration = Duration::from_secs(2);
/// Biel, gdy Windows jej nie poda. Tyle ma pulpit bez HDR.
const PLAIN_WHITE: f32 = 80.;

pub(super) struct Session {
    pub opened: Instant,
    monitor: HMONITOR,
    /// Nazwa w stylu `\\.\DISPLAY1`.
    device: [u16; 32],
    turn: Turn,
    white: f32,
    checked: Instant,
    is_new: bool,
    is_masked: bool,
    // Kolejność pól to kolejność zwalniania.
    shrinker: Option<Shrinker>,
    duplication: IDXGIOutputDuplication,
    card: Card,
}

impl Session {
    pub fn open() -> Result<Self> {
        let monitor = monitor::primary();
        let (adapter, output) = find(monitor)?;
        let card = Card::open(&adapter.cast()?)?;
        // SAFETY: urządzenie powstało na karcie, do której należy wyjście.
        unsafe {
            let info = output.GetDesc()?;
            let white = monitor::white_nits(&info.DeviceName).unwrap_or(PLAIN_WHITE);
            let duplication = duplicate(&output, &card, white)?;
            let turn = match duplication.GetDesc().Rotation {
                DXGI_MODE_ROTATION_ROTATE90 => Turn::Right,
                DXGI_MODE_ROTATION_ROTATE180 => Turn::Half,
                DXGI_MODE_ROTATION_ROTATE270 => Turn::Left,
                _ => Turn::None,
            };
            Ok(Self {
                opened: Instant::now(),
                monitor,
                device: info.DeviceName,
                turn,
                white,
                checked: Instant::now(),
                is_new: true,
                is_masked: false,
                shrinker: None,
                duplication,
                card,
            })
        }
    }

    /// Opis do dziennika. `None`, dopóki nie przyszedł żaden obraz.
    pub fn describe(&self) -> Option<String> {
        let shape = self.shrinker.as_ref()?.shape;
        let mut text = format!("duplication {}x{}", shape.width, shape.height);
        match shape.pixels {
            Pixels::Bgra8 => text += " BGRA8",
            Pixels::Half => text += &format!(" FP16, SDR white {:.0} nits", self.white),
        }
        match shape.turn {
            Turn::None => {}
            Turn::Right => text += ", turned 90",
            Turn::Half => text += ", turned 180",
            Turn::Left => text += ", turned 270",
        }
        Some(text)
    }

    #[cfg(test)]
    pub fn white_nits(&self) -> Option<f32> {
        monitor::white_nits(&self.device)
    }

    #[cfg(test)]
    pub fn into_card(self) -> Card {
        self.card
    }

    /// Czy karta nie skończyła jeszcze zleconej pracy.
    pub fn is_busy(&self) -> bool {
        self.shrinker.as_ref().is_some_and(Shrinker::is_busy)
    }

    /// Zleca zmniejszenie nowego obrazu. Czeka na zmianę pulpitu najwyżej
    /// `patience`, a jeśli karta ma już pracę, nie czeka wcale.
    pub fn send(&mut self, patience: Duration) -> Result<()> {
        self.recheck()?;
        if self
            .shrinker
            .as_ref()
            .is_some_and(|shrinker| !shrinker.has_room())
        {
            return Ok(());
        }
        let patience = if self.is_busy() {
            Duration::ZERO
        } else {
            patience
        };
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut picture = None;
        // SAFETY: miejsca na wyniki żyją do końca wywołania.
        let result = unsafe {
            self.duplication
                .AcquireNextFrame(patience.as_millis() as u32, &mut info, &mut picture)
        };
        match result {
            Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(()),
            result => result?,
        }
        // Bez nowego obrazu Windows zgłasza sam ruch kursora.
        let is_fresh = info.LastPresentTime != 0 || self.is_new;
        let sent = match picture {
            Some(picture) if is_fresh => self.shrink(&picture),
            _ => Ok(()),
        };
        // Zlecona kopia dostanie obraz sprzed oddania, a gra nie czeka na nas.
        // SAFETY: obraz odebraliśmy wyżej, także gdy zlecenie się nie udało.
        let released = unsafe { self.duplication.ReleaseFrame() };
        sent.and(released)?;
        if info.ProtectedContentMaskedOut.as_bool() && !self.is_masked {
            self.is_masked = true;
            crate::trace::note("screen", "protected content is shown as black");
        }
        Ok(())
    }

    /// Najnowszy gotowy obraz. Bez niego zostaje poprzedni.
    pub fn collect(&mut self, patience: Duration) -> Result<Option<ImageFrame>> {
        let Some(shrinker) = &mut self.shrinker else {
            return Ok(None);
        };
        let white = self.white / PLAIN_WHITE;
        let rgba = shrinker.collect(&mut self.card, patience, white)?;
        Ok(rgba.and_then(|rgba| ImageFrame::from_rgba(rgba).ok()))
    }

    fn shrink(&mut self, picture: &IDXGIResource) -> Result<()> {
        let picture: ID3D11Texture2D = picture.cast()?;
        // Program na pełnym ekranie może zmienić format bez zerwania sesji.
        let shape = Shape::of(&picture, self.turn)?;
        let shrinker = match &mut self.shrinker {
            Some(shrinker) if shrinker.shape == shape => shrinker,
            other => other.insert(Shrinker::new(&self.card, shape)?),
        };
        shrinker.send(&self.card, &picture)?;
        self.is_new = false;
        Ok(())
    }

    fn recheck(&mut self) -> Result<()> {
        if self.checked.elapsed() < RECHECK {
            return Ok(());
        }
        self.checked = Instant::now();
        if monitor::primary() != self.monitor {
            return Err(DXGI_ERROR_ACCESS_LOST.into());
        }
        let shape = self.shrinker.as_ref().map(|shrinker| shrinker.shape.pixels);
        if shape == Some(Pixels::Half)
            && let Some(white) = monitor::white_nits(&self.device)
        {
            self.white = white;
        }
        Ok(())
    }
}

/// W laptopie z dwiema kartami monitor należy tylko do jednej z nich.
fn find(monitor: HMONITOR) -> Result<(IDXGIAdapter1, IDXGIOutput)> {
    // SAFETY: zwykłe odczyty, interfejsy zwalnia Rust.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for adapter in (0..64).map_while(|index| factory.EnumAdapters1(index).ok()) {
            for output in (0..64).map_while(|index| adapter.EnumOutputs(index).ok()) {
                if output.GetDesc()?.Monitor == monitor {
                    return Ok((adapter, output));
                }
            }
        }
    }
    Err(DXGI_ERROR_NOT_FOUND.into())
}

fn duplicate(output: &IDXGIOutput, card: &Card, white: f32) -> Result<IDXGIOutputDuplication> {
    let formats = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM];
    let modern = output
        .cast::<IDXGIOutput5>()
        // SAFETY: urządzenie żyje dłużej niż powielanie.
        .and_then(|output| unsafe { output.DuplicateOutput1(&card.device, 0, &formats) });
    with_legacy(modern, white, || {
        // SAFETY: jak wyżej.
        output
            .cast::<IDXGIOutput1>()
            .and_then(|output| unsafe { output.DuplicateOutput(&card.device) })
    })
}

/// Odmowa któregokolwiek API obowiązuje także pozostałe ścieżki.
pub(super) fn with_legacy<T>(
    modern: Result<T>,
    white: f32,
    legacy: impl FnOnce() -> Result<T>,
) -> Result<T> {
    modern.or_else(|error: Error| {
        // Starsza droga zamienia HDR na 8 bitów z bielą 80 nitów, czyli dużo
        // za jasno. GDI robi to dobrze, więc wtedy oddajemy mu pierwszeństwo.
        if super::Source::denied(&error) || white > PLAIN_WHITE {
            return Err(error);
        }
        legacy().map_err(|older| {
            if super::Source::denied(&older) {
                older
            } else {
                error
            }
        })
    })
}
