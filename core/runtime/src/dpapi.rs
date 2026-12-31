//! Windows data protection for local credentials bound to the current user.
use std::io;
use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

pub fn protect(bytes: &[u8]) -> io::Result<Vec<u8>> {
    convert(bytes, true)
}

pub fn unprotect(bytes: &[u8]) -> io::Result<Vec<u8>> {
    convert(bytes, false)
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
        let result = if output.cbData == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec()
        };
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(result)
    }
}
