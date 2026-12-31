//! Windows LED SDK lookup. One transaction covers both registry views.
//! Save and restore only the original G HUB LED SDK default in each view.
use std::{
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::Path,
    ptr::null_mut,
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, HANDLE,
        },
        Storage::FileSystem::{CommitTransaction, CreateTransaction},
        System::Registry::*,
    },
    core::{HSTRING, PCWSTR, w},
};

// Keep the original REG_SZ next to the corresponding default. Both are
// committed together, even across a reboot or an update of the hub.
pub(super) const PREVIOUS: PCWSTR = w!("NGineHub.PreviousGHubLED");

pub(super) struct Transaction(HANDLE);

impl Transaction {
    pub fn new() -> io::Result<Self> {
        // SAFETY: no optional attributes, description or custom transaction ID.
        Ok(Self(unsafe {
            CreateTransaction(null_mut(), null_mut(), 0, 0, 0, 0, None)?
        }))
    }

    pub fn commit(self) -> io::Result<()> {
        unsafe { CommitTransaction(self.0)? };
        Ok(())
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        // Closing the last handle also rolls back every uncommitted operation.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Binding {
    Free,
    GHub,
    Ours,
    Damaged,
    Other,
}

pub(super) struct Entry {
    root: HKEY,
    name: HSTRING,
    view: REG_SAM_FLAGS,
}

pub(super) fn providers() -> [Entry; 2] {
    [KEY_WOW64_32KEY, KEY_WOW64_64KEY].map(|view| Entry {
        root: HKEY_LOCAL_MACHINE,
        name: HSTRING::from(
            r"SOFTWARE\Classes\CLSID\{A6519E67-7632-4375-AFDF-CAA889744403}\ServerBinary",
        ),
        view,
    })
}

pub(super) fn value(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

enum Value {
    Missing,
    String(Vec<u16>),
    Other,
}

impl Value {
    fn path(&self, expected: &Path) -> Option<&[u16]> {
        let Self::String(raw) = self else { return None };
        let path = std::ffi::OsString::from_wide(raw.strip_suffix(&[0])?);
        path.eq_ignore_ascii_case(expected.as_os_str())
            .then_some(raw)
    }

    // None means the installation directory was removed. The registry can
    // still recover a saved G HUB path. An intact marker must match exactly.
    fn valid_backup(&self, ghub: &Path, expected: Option<bool>) -> bool {
        match self {
            Self::Missing => expected != Some(true),
            _ => expected != Some(false) && self.path(ghub).is_some(),
        }
    }
}

impl Key {
    fn read(&self, name: PCWSTR) -> io::Result<Value> {
        // A bounded read also rejects embedded NULs, trailing data and
        // non-string types when comparing with the fixed provider paths.
        let mut actual = vec![0u16; 32768];
        let mut bytes = size_of_val(actual.as_slice()) as u32;
        let mut kind = REG_VALUE_TYPE::default();
        // SAFETY: buffer has exactly 'bytes' initialized bytes. Querying the
        // raw value avoids expanding foreign strings or following their paths.
        let error = unsafe {
            RegQueryValueExW(
                self.0,
                name,
                None,
                Some(&mut kind),
                Some(actual.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        if error == ERROR_FILE_NOT_FOUND {
            return Ok(Value::Missing);
        }
        if error == ERROR_MORE_DATA {
            return Ok(Value::Other);
        }
        error.ok()?;
        if kind != REG_SZ || !bytes.is_multiple_of(2) {
            return Ok(Value::Other);
        }
        actual.truncate(bytes as usize / 2);
        Ok(Value::String(actual))
    }

    fn write(&self, name: PCWSTR, raw: &[u16]) -> io::Result<()> {
        // SAFETY: the initialized UTF-16 allocation outlives the call.
        unsafe {
            let bytes = std::slice::from_raw_parts(raw.as_ptr().cast::<u8>(), size_of_val(raw));
            RegSetValueExW(self.0, name, None, REG_SZ, Some(bytes)).ok()?;
        }
        Ok(())
    }
}

impl Entry {
    #[cfg(test)]
    pub(super) fn test(name: String) -> Self {
        Self {
            root: HKEY_CURRENT_USER,
            name: name.into(),
            view: KEY_WOW64_64KEY,
        }
    }

    fn open(&self, tx: Option<&Transaction>) -> io::Result<Option<Key>> {
        let mut raw = HKEY::default();
        // SAFETY: root is predefined. A returned key owns its handle.
        let error = unsafe {
            if let Some(tx) = tx {
                RegOpenKeyTransactedW(
                    self.root,
                    &self.name,
                    None,
                    KEY_QUERY_VALUE | KEY_SET_VALUE | self.view,
                    &mut raw,
                    tx.0,
                    None,
                )
            } else {
                RegOpenKeyExW(
                    self.root,
                    &self.name,
                    None,
                    KEY_QUERY_VALUE | self.view,
                    &mut raw,
                )
            }
        };
        if matches!(error, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
            return Ok(None);
        }
        error.ok()?;
        Ok(Some(Key(raw)))
    }

    pub fn binding(&self, path: &Path, ghub: &Path, expected: Option<bool>) -> io::Result<Binding> {
        let Some(key) = self.open(None)? else {
            return Ok(Binding::Free);
        };
        let current = key.read(PCWSTR::null())?;
        Ok(if current.path(path).is_some() {
            if key.read(PREVIOUS)?.valid_backup(ghub, expected) {
                Binding::Ours
            } else {
                Binding::Damaged
            }
        } else if current.path(ghub).is_some() && matches!(key.read(PREVIOUS)?, Value::Missing) {
            Binding::GHub
        } else {
            Binding::Other
        })
    }

    /// Return whether this view needs its original default restored.
    pub fn enable(&self, tx: &Transaction, path: &Path, ghub: &Path) -> io::Result<bool> {
        let Some(key) = self.open(Some(tx))? else {
            self.create(tx, path)?;
            return Ok(false);
        };
        let current = key.read(PCWSTR::null())?;
        let original = current.path(ghub).ok_or(io::ErrorKind::AlreadyExists)?;
        if !matches!(key.read(PREVIOUS)?, Value::Missing) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        key.write(PREVIOUS, original)?;
        key.write(PCWSTR::null(), &value(path))?;
        Ok(true)
    }

    pub fn create(&self, tx: &Transaction, path: &Path) -> io::Result<()> {
        let mut raw = HKEY::default();
        let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
        // SAFETY: paths are internal. Only a newly-created key can receive data.
        unsafe {
            RegCreateKeyTransactedW(
                self.root,
                &self.name,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | self.view,
                None,
                &mut raw,
                Some(&mut disposition),
                tx.0,
                None,
            )
            .ok()?;
        }
        let key = Key(raw);
        if disposition != REG_CREATED_NEW_KEY {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        key.write(PCWSTR::null(), &value(path))
    }

    pub fn disable(
        &self,
        tx: &Transaction,
        path: &Path,
        ghub: &Path,
        expected: Option<bool>,
    ) -> io::Result<()> {
        let Some(key) = self.open(Some(tx))? else {
            return Ok(());
        };
        let ours = key.read(PCWSTR::null())?.path(path).is_some();
        let backup = key.read(PREVIOUS)?;
        if ours && !backup.valid_backup(ghub, expected) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if (ours || expected == Some(true))
            && let Some(original) = backup.path(ghub)
        {
            if ours {
                key.write(PCWSTR::null(), original)?;
            }
            // A vendor update may have replaced just the default. In
            // that case discard our saved copy, leaving the new value.
            unsafe { RegDeleteValueW(key.0, PREVIOUS).ok()? };
            return Ok(());
        }
        if !ours {
            return Ok(());
        }
        let (mut children, mut values) = (0, 0);
        // SAFETY: compare and remove in the same transaction. Leave any
        // third-party values and subkeys in place, including the parent CLSID.
        unsafe {
            RegDeleteValueW(key.0, None).ok()?;
            RegQueryInfoKeyW(
                key.0,
                None,
                None,
                None,
                Some(&mut children),
                None,
                None,
                Some(&mut values),
                None,
                None,
                None,
                None,
            )
            .ok()?;
            if children == 0 && values == 0 {
                RegDeleteKeyTransactedW(self.root, &self.name, self.view.0, None, tx.0, None)
                    .ok()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
impl Entry {
    pub(super) fn test_read(&self, name: PCWSTR) -> Option<Vec<u16>> {
        let key = self.open(None).unwrap()?;
        match key.read(name).unwrap() {
            Value::String(raw) => Some(raw),
            Value::Missing => None,
            Value::Other => panic!("unexpected registry type"),
        }
    }

    pub(super) fn test_write(&self, name: PCWSTR, raw: Option<&[u16]>) {
        assert_eq!(self.root, HKEY_CURRENT_USER);
        let tx = Transaction::new().unwrap();
        let key = self.open(Some(&tx)).unwrap().unwrap();
        if let Some(raw) = raw {
            key.write(name, raw).unwrap();
        } else {
            unsafe { RegDeleteValueW(key.0, name).ok().unwrap() };
        }
        drop(key);
        tx.commit().unwrap();
    }
}

#[cfg(test)]
impl Drop for Entry {
    fn drop(&mut self) {
        if self.root == HKEY_CURRENT_USER
            && self
                .name
                .to_string_lossy()
                .starts_with(r"Software\NGineHub.LED.Test.")
        {
            unsafe {
                let _ = RegDeleteKeyW(self.root, &self.name);
            }
        }
    }
}
