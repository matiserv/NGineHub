//! Jeden wybór języka dla huba, paneli i silników. Odczyt w gorącej
//! ścieżce renderowania to tylko atomowy odczyt numeru języka.
pub use ngine_i18n::source_label;
use std::io;
use std::path::PathBuf;
use std::sync::{
    OnceLock,
    atomic::{AtomicU8, Ordering},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Language {
    Pl,
    En,
    De,
    Fr,
}

impl Language {
    pub const ALL: [Self; 4] = [Self::Pl, Self::En, Self::De, Self::Fr];

    pub fn code(self) -> &'static str {
        match self {
            Self::Pl => "pl",
            Self::En => "en",
            Self::De => "de",
            Self::Fr => "fr",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Pl => "Polski",
            Self::En => "English",
            Self::De => "Deutsch",
            Self::Fr => "Français",
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|lang| lang.code().eq_ignore_ascii_case(code.trim()))
    }
}

fn file() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("language.txt"))
}

fn read_language(path: &std::path::Path) -> Option<Language> {
    Language::parse(&std::fs::read_to_string(path).ok()?)
}

/// Background processes keep running across a language change in the Hub.
/// A partial or inaccessible settings file must not reset the current language.
pub fn refresh_language() {
    if let Some(lang) = file().ok().and_then(|path| read_language(&path)) {
        selected().store(lang as u8, Ordering::Relaxed);
    }
}

fn selected() -> &'static AtomicU8 {
    static LANGUAGE: OnceLock<AtomicU8> = OnceLock::new();
    LANGUAGE.get_or_init(|| {
        let lang = file()
            .ok()
            .and_then(|path| read_language(&path))
            .unwrap_or(Language::Pl);
        AtomicU8::new(lang as u8)
    })
}

pub fn language() -> Language {
    Language::ALL[selected().load(Ordering::Relaxed) as usize]
}

/// Keep the screenshot harness entirely independent of saved settings.
#[cfg(debug_assertions)]
pub fn preview_language(lang: Language) {
    selected().store(lang as u8, Ordering::Relaxed);
}

/// Format liczby widocznej w interfejsie. Dane protokołu, pliki ustawień
/// i identyfikatory sprzętu używają własnego, stałego formatu.
pub fn decimal(value: f32, places: usize) -> String {
    let text = format!("{value:.places$}");
    if language() == Language::En {
        text
    } else {
        text.replace('.', ",")
    }
}

pub fn set_language(lang: Language) -> io::Result<()> {
    let path = file()?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, lang.code())?;
    selected().store(lang as u8, Ordering::Relaxed);
    Ok(())
}

ngine_i18n::static_labels!();

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn magnetic_options_keep_their_translation_across_live_language_changes() {
        for captions in [
            ngine_i18n::translations!("device.snap.last"),
            ngine_i18n::translations!("device.snap.neither"),
            ngine_i18n::translations!("device.socd.both"),
            ngine_i18n::translations!("via.socd.first"),
            ngine_i18n::translations!("via.socd.second"),
            ngine_i18n::translations!("device.dks.press_and_release"),
            ngine_i18n::translations!("device.magnetic.none"),
        ] {
            for lang in Language::ALL {
                assert_eq!(label_in(captions[0], lang), captions[lang as usize]);
            }
        }
    }

    #[test]
    fn supported_languages_round_trip() {
        for lang in Language::ALL {
            assert_eq!(Language::parse(lang.code()), Some(lang));
        }
        assert_eq!(Language::parse("DE\n"), Some(Language::De));
        assert_eq!(Language::parse("xx"), None);
    }
}
