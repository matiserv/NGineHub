//! Jeden wybór języka dla huba, paneli i silników. Odczyt w gorącej
//! ścieżce renderowania to tylko atomowy odczyt numeru języka.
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
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(dir.join("NGineHub").join("language.txt"))
}

fn selected() -> &'static AtomicU8 {
    static LANGUAGE: OnceLock<AtomicU8> = OnceLock::new();
    LANGUAGE.get_or_init(|| {
        let lang = file()
            .and_then(std::fs::read_to_string)
            .ok()
            .and_then(|code| Language::parse(&code))
            .unwrap_or(Language::Pl);
        AtomicU8::new(lang as u8)
    })
}

pub fn language() -> Language {
    Language::ALL[selected().load(Ordering::Relaxed) as usize]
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
    fn supported_languages_round_trip() {
        for lang in Language::ALL {
            assert_eq!(Language::parse(lang.code()), Some(lang));
        }
        assert_eq!(Language::parse("DE\n"), Some(Language::De));
        assert_eq!(Language::parse("xx"), None);
    }
}
