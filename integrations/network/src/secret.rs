//! Klucze do lamp. Na dysku leżą zaszyfrowane dla tego konta Windows, więc
//! skopiowany plik nikomu innemu nic nie daje.

use std::{fmt, io};

use base64::{Engine, prelude::BASE64_STANDARD};
use ngine_core::dpapi;
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

impl Secret {
    pub fn seal(text: &str) -> io::Result<Self> {
        let sealed = dpapi::protect(text.as_bytes())?;
        Ok(Self(BASE64_STANDARD.encode(sealed)))
    }

    pub fn open(&self) -> io::Result<String> {
        let sealed = BASE64_STANDARD.decode(&self.0).map_err(invalid)?;
        String::from_utf8(dpapi::unprotect(&sealed)?).map_err(invalid)
    }
}

/// Bez treści błędu, bo mogłaby zawierać kawałek klucza.
fn invalid<E>(_: E) -> io::Error {
    io::ErrorKind::InvalidData.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_never_stored_or_shown_in_plain_text() {
        let secret = Secret::seal("przykład-klucza").unwrap();
        assert_eq!(secret.open().unwrap(), "przykład-klucza");
        assert_eq!(format!("{secret:?}"), "Secret");
        let stored = serde_json::to_string(&secret).unwrap();
        assert!(!stored.contains("klucza"));
        let raw = BASE64_STANDARD.decode(&secret.0).unwrap();
        assert!(!raw.windows(6).any(|part| part == b"klucza"));
    }

    #[test]
    fn a_damaged_key_is_an_error() {
        for text in ["", "AAAA", "to nie jest base64"] {
            assert!(Secret(text.into()).open().is_err());
        }
    }
}
