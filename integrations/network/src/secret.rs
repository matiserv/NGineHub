//! Klucze do lamp. Na dysku leżą zaszyfrowane dla tego konta Windows, więc
//! skopiowany plik nikomu innemu nic nie daje.

use std::{fmt, io};

use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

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
        let sealed = convert(text.as_bytes(), true)?;
        Ok(Self(BASE64_STANDARD.encode(sealed)))
    }

    pub fn open(&self) -> io::Result<String> {
        let sealed = BASE64_STANDARD.decode(&self.0).map_err(invalid)?;
        String::from_utf8(convert(&sealed, false)?).map_err(invalid)
    }
}

/// Bez treści błędu, bo mogłaby zawierać kawałek klucza.
fn invalid<E>(_: E) -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn convert(bytes: &[u8], protect: bool) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(invalid)?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let flags = CRYPTPROTECT_UI_FORBIDDEN;
    // SAFETY: wejście żyje do końca wywołania i system go nie zmienia.
    unsafe {
        if protect {
            CryptProtectData(&input, None, None, None, None, flags, &mut output)
        } else {
            CryptUnprotectData(&input, None, None, None, None, flags, &mut output)
        }
    }
    .map_err(invalid)?;
    // SAFETY: po sukcesie system oddaje bufor tej długości, a my go zwalniamy.
    unsafe {
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(result)
    }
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
