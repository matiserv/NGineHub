//! Modele znane integracjom. Test w hubie układa z nich plik `checked.md`.

use crate::DeviceKind;

/// Od najpewniejszego. Przy powtórzonej nazwie wygrywa pierwszy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Support {
    /// Ktoś sprawdził program na prawdziwym egzemplarzu.
    Checked,
    /// Obsługa napisana według opisu protokołu, bez próby na sprzęcie.
    Expected,
    /// Program podaje nazwę i niczego nie wysyła.
    Recognised,
}

pub struct Listed {
    pub kind: DeviceKind,
    pub name: String,
    pub support: Support,
}

impl Listed {
    pub fn new(kind: DeviceKind, name: impl Into<String>, support: Support) -> Self {
        Self {
            kind,
            name: name.into(),
            support,
        }
    }

    /// Model bez próby na sprzęcie.
    pub fn unchecked(kind: DeviceKind, name: impl Into<String>, has_settings: bool) -> Self {
        let support = if has_settings {
            Support::Expected
        } else {
            Support::Recognised
        };
        Self::new(kind, name, support)
    }
}
