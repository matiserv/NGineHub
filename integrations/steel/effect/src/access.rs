//! Prawa do wymiany danych między usługą dźwięku a kontem instalującym efekt.

use windows::Win32::Foundation::{E_INVALIDARG, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::core::{HSTRING, Result};

pub(crate) struct Access(pub PSECURITY_DESCRIPTOR);

impl Access {
    pub fn for_user(sid: &str) -> Result<Self> {
        // SID jest zapisywany przez instalator. Nie wstawiamy do SDDL
        // dowolnego tekstu z rejestru.
        if !sid.starts_with("S-1-") || !sid[2..].bytes().all(|c| c.is_ascii_digit() || c == b'-') {
            return Err(E_INVALIDARG.into());
        }
        // SYSTEM, administratorzy, usługa lokalna, ograniczony token audio
        // oraz jedno konto z prawem odczytu i zapisu.
        let sddl = format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;LS)(A;;GA;;;WR)(A;;GRGW;;;{sid})");
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(sddl),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )?;
        }
        Ok(Self(descriptor))
    }

    pub fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        }
    }
}

impl Drop for Access {
    fn drop(&mut self) {
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_requires_a_numeric_sid() {
        assert!(Access::for_user("S-1-5-21-1-2-3-1001").is_ok());
        for invalid in ["", "IU", "S-1-5-18)(A;;GA;;;WD"] {
            assert!(Access::for_user(invalid).is_err());
        }
    }
}
