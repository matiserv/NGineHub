//! NVIDIA Audio Effects SDK, wczytywane z folderu użytkownika.
//!
//! Bibliotek ani modeli nie dołączamy: pobiera je użytkownik własnym kluczem.

use std::ffi::{CStr, CString, c_char, c_void};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
    LoadLibraryExW,
};
use windows::core::{HSTRING, PCSTR};

use super::{Engine, HOP};

type Handle = *mut c_void;
type Create = unsafe extern "C" fn(*const c_char, *mut Handle) -> i32;
type Destroy = unsafe extern "C" fn(Handle) -> i32;
type SetU32 = unsafe extern "C" fn(Handle, *const c_char, u32) -> i32;
type SetFloat = unsafe extern "C" fn(Handle, *const c_char, f32) -> i32;
type SetString = unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> i32;
type GetU32 = unsafe extern "C" fn(Handle, *const c_char, *mut u32) -> i32;
type Load = unsafe extern "C" fn(Handle) -> i32;
type Run = unsafe extern "C" fn(Handle, *const *const f32, *mut *mut f32, u32, u32) -> i32;

struct Library {
    module: HMODULE,
    create: Create,
    destroy: Destroy,
    set_u32: SetU32,
    set_float: Option<SetFloat>,
    set_string: SetString,
    get_u32: GetU32,
    load: Load,
    run: Run,
}

impl Library {
    fn open(path: &Path) -> Result<Self> {
        unsafe {
            let module = LoadLibraryExW(
                &HSTRING::from(path),
                None,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )
            .with_context(|| format!("nie wczytano {}", path.display()))?;
            macro_rules! symbol {
                ($name:literal,$ty:ty) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(
                        GetProcAddress(module, PCSTR($name.as_ptr().cast()))
                            .with_context(|| format!("biblioteka nie ma {:?}", $name))?,
                    )
                };
            }
            Ok(Self {
                module,
                create: symbol!(c"NvAFX_CreateEffect", Create),
                destroy: symbol!(c"NvAFX_DestroyEffect", Destroy),
                set_u32: symbol!(c"NvAFX_SetU32", SetU32),
                set_float: GetProcAddress(module, PCSTR(c"NvAFX_SetFloat".as_ptr().cast())).map(
                    |f| std::mem::transmute::<unsafe extern "system" fn() -> isize, SetFloat>(f),
                ),
                set_string: symbol!(c"NvAFX_SetString", SetString),
                get_u32: symbol!(c"NvAFX_GetU32", GetU32),
                load: symbol!(c"NvAFX_Load", Load),
                run: symbol!(c"NvAFX_Run", Run),
            })
        }
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        let _ = unsafe { FreeLibrary(self.module) };
    }
}

struct Effect {
    handle: Handle,
    frame: usize,
}

pub struct Nvidia {
    effects: Vec<Effect>,
    library: Library,
}

// SAFETY: uchwytów używa zawsze tylko wątek, który ma ten obiekt.
unsafe impl Send for Nvidia {}

impl Nvidia {
    pub fn new(channels: usize, folder: Option<PathBuf>) -> Result<Self> {
        let folder = folder.context("nie wskazano folderu z NVIDIA Audio Effects SDK")?;
        let files = files_below(&folder);
        let core = pick_library(&files)?;
        let (selector, model) = pick_model(&files)
            .context("w folderze nie ma modelu 48 kHz (dereverb_denoiser albo denoiser)")?;

        let mut nvidia = Self {
            effects: Vec::new(),
            library: Library::open(core)?,
        };
        for _ in 0..channels {
            let effect = nvidia.effect(selector, model)?;
            nvidia.effects.push(effect);
        }
        nvidia.set_strength(1.0);
        nvidia.process(&mut vec![[0.0; HOP]; channels])?;
        Ok(nvidia)
    }

    fn effect(&self, selector: &CStr, model: &Path) -> Result<Effect> {
        let lib = &self.library;
        let mut effect = Effect {
            handle: std::ptr::null_mut(),
            frame: 0,
        };
        let model = CString::new(model.to_string_lossy().as_bytes())?;
        unsafe {
            check(
                "utworzenie efektu",
                (lib.create)(selector.as_ptr(), &mut effect.handle),
            )?;
            // Od tej chwili każdy błąd musi zwolnić uchwyt.
            let result = (|| {
                let handle = effect.handle;
                let u32s = |names: &[&CStr], value: u32| {
                    names
                        .iter()
                        .any(|n| (lib.set_u32)(handle, n.as_ptr(), value) == 0)
                };
                check(
                    "wskazanie modelu",
                    (lib.set_string)(handle, c"model_path".as_ptr(), model.as_ptr()),
                )?;
                ensure!(
                    u32s(&[c"input_sample_rate", c"sample_rate"], 48_000),
                    "SDK nie przyjęło 48 kHz"
                );
                u32s(&[c"use_default_gpu"], 1);
                check("wczytanie modelu", (lib.load)(handle))?;
                let mut frame = 0;
                let known = [c"num_samples_per_input_frame", c"num_samples_per_frame"]
                    .iter()
                    .any(|n| (lib.get_u32)(handle, n.as_ptr(), &mut frame) == 0);
                ensure!(
                    known && frame > 0 && HOP.is_multiple_of(frame as usize),
                    "nieobsługiwana długość ramki: {frame}"
                );
                Ok(frame as usize)
            })();
            match result {
                Ok(frame) => effect.frame = frame,
                Err(error) => {
                    (lib.destroy)(effect.handle);
                    return Err(error);
                }
            }
        }
        Ok(effect)
    }
}

impl Engine for Nvidia {
    fn process(&mut self, planes: &mut [[f32; HOP]]) -> Result<()> {
        for (effect, plane) in self.effects.iter().zip(planes) {
            let input = *plane;
            for (from, to) in input
                .chunks_exact(effect.frame)
                .zip(plane.chunks_exact_mut(effect.frame))
            {
                let (from, mut to) = (from.as_ptr(), to.as_mut_ptr());
                check("czyszczenie", unsafe {
                    (self.library.run)(effect.handle, &from, &mut to, effect.frame as u32, 1)
                })?;
            }
        }
        Ok(())
    }

    fn set_strength(&mut self, strength: f32) {
        if let Some(set) = self.library.set_float {
            for effect in &self.effects {
                unsafe { set(effect.handle, c"intensity_ratio".as_ptr(), strength) };
            }
        }
    }
}

impl Drop for Nvidia {
    fn drop(&mut self) {
        for effect in &self.effects {
            unsafe { (self.library.destroy)(effect.handle) };
        }
    }
}

fn check(what: &str, status: i32) -> Result<()> {
    if status != 0 {
        bail!("NVIDIA: {what} nie powiodło się (kod {status})");
    }
    Ok(())
}

fn file_name(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("")
}

fn files_below(folder: &Path) -> Vec<PathBuf> {
    fn walk(folder: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth > 0 {
                    walk(&path, depth - 1, out);
                }
            } else {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(folder, 6, &mut out);
    out
}

/// Na jednej stronie NVIDIA daje też wersję dla komputerów z procesorem ARM,
/// a Windows mówi o niej tylko „nie jest prawidłową aplikacją”.
fn pick_library(files: &[PathBuf]) -> Result<&Path> {
    const X64: u16 = 0x8664;
    const ARM64: u16 = 0xaa64;
    let mut found = files
        .iter()
        .filter(|f| file_name(f).eq_ignore_ascii_case("nvaudioeffects.dll"))
        .map(|f| (f.as_path(), machine(f)))
        .collect::<Vec<_>>();
    found.sort_by_key(|(_, machine)| *machine != Some(X64));
    match found.first() {
        None => bail!("w folderze nie ma NVAudioEffects.dll"),
        Some((_, Some(ARM64))) => bail!("{}", ngine_core::t!("steel.mic.sdk_arm")),
        Some((path, _)) => Ok(path),
    }
}

/// Procesor, dla którego zbudowano bibliotekę, z nagłówka PE.
fn machine(path: &Path) -> Option<u16> {
    let mut file = fs::File::open(path).ok()?;
    let mut start = [0; 64];
    file.read_exact(&mut start).ok()?;
    let header = u32::from_le_bytes(start[60..].try_into().ok()?);
    file.seek(SeekFrom::Start(header.into())).ok()?;
    let mut header = [0; 6];
    file.read_exact(&mut header).ok()?;
    let valid = start.starts_with(b"MZ") && header.starts_with(b"PE\0\0");
    valid.then(|| u16::from_le_bytes([header[4], header[5]]))
}

/// Model usuwający też pogłos ma pierwszeństwo przed samym odszumianiem,
/// a wersja dla kart RTX 50 przed pozostałymi.
fn pick_model(files: &[PathBuf]) -> Option<(&'static CStr, &Path)> {
    let models = || {
        files
            .iter()
            .filter(|f| {
                f.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("trtpkg"))
            })
            .filter(|f| file_name(f).contains("48k"))
            .map(|f| (f.as_path(), f.to_string_lossy().to_lowercase()))
    };
    let best = |wanted: fn(&str) -> bool| {
        models()
            .filter(|(path, _)| wanted(&file_name(path).to_lowercase()))
            .max_by_key(|(_, text)| text.contains("blackwell"))
            .map(|(path, _)| path)
    };
    best(|n| n.contains("dereverb") && n.contains("denoiser"))
        .map(|path| (c"dereverb_denoiser", path))
        .or_else(|| {
            best(|n| n.contains("denoiser") && !n.contains("dereverb"))
                .map(|path| (c"denoiser", path))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_dereverb_and_the_right_card() {
        let files: Vec<PathBuf> = [
            "features/nvafxdenoiser/models/blackwell/denoiser_48k.trtpkg",
            "features/nvafxdereverb_denoiser/models/ada/dereverb_denoiser_48k.trtpkg",
            "features/nvafxdereverb_denoiser/models/blackwell/dereverb_denoiser_48k.trtpkg",
            "features/nvafxdereverb_denoiser/models/blackwell/dereverb_denoiser_16k.trtpkg",
        ]
        .map(PathBuf::from)
        .into();
        assert_eq!(
            pick_model(&files).unwrap(),
            (c"dereverb_denoiser", files[2].as_path())
        );
        assert_eq!(pick_model(&files[..1]).unwrap().0, c"denoiser");
        assert!(pick_model(&files[3..]).is_none());
    }

    #[test]
    fn a_library_for_arm_is_named_and_never_loaded() {
        let folder = std::env::temp_dir().join(format!("steelngine-afx-{}", std::process::id()));
        let library = |place: &str, machine: u16| {
            let mut bytes = vec![0; 80];
            bytes[..2].copy_from_slice(b"MZ");
            bytes[60] = 64;
            bytes[64..68].copy_from_slice(b"PE\0\0");
            bytes[68..70].copy_from_slice(&machine.to_le_bytes());
            let path = folder.join(place).join("NVAudioEffects.dll");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, bytes).unwrap();
            path
        };
        let arm = library("arm", 0xaa64);
        let error = pick_library(std::slice::from_ref(&arm)).unwrap_err();
        assert_eq!(error.to_string(), ngine_core::t!("steel.mic.sdk_arm"));
        // Gdy obok leży właściwa, wybieramy ją.
        let x64 = library("x64", 0x8664);
        assert_eq!(pick_library(&[arm, x64.clone()]).unwrap(), x64);
        assert!(pick_library(&[]).is_err());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn missing_sdk_is_an_error_not_a_crash() {
        assert!(Nvidia::new(1, None).is_err());
        assert!(Nvidia::new(1, Some("C:/nie/ma/takiego/folderu".into())).is_err());
    }
}
