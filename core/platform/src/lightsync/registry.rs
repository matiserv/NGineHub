//! Windows LED SDK lookup. One transaction covers both registry views.
//! Save and restore only the original G HUB LED SDK default in each view.
//! Windows can shut down registry transactions until the next restart. The same
//! steps then run directly and are undone one by one if the switch fails.
use std::{
    cell::RefCell,
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::Path,
    ptr::null_mut,
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND,
            ERROR_RM_NOT_ACTIVE, HANDLE, WIN32_ERROR,
        },
        Storage::FileSystem::{CommitTransaction, CreateTransaction},
        System::Registry::*,
    },
    core::{HSTRING, PCWSTR, w},
};

// Keep the original REG_SZ next to the corresponding default. Both are
// committed together, even across a reboot or an update of the hub.
pub(super) const PREVIOUS: PCWSTR = w!("NGineHub.PreviousGHubLED");

pub(super) struct Transaction<'a> {
    handle: HANDLE,
    /// Changes made outside the transaction, oldest first.
    direct: RefCell<Vec<Step<'a>>>,
}

impl Transaction<'_> {
    pub fn new() -> io::Result<Self> {
        // SAFETY: no optional attributes, description or custom transaction ID.
        let handle = unsafe { CreateTransaction(null_mut(), null_mut(), 0, 0, 0, 0, None)? };
        Ok(Self {
            handle,
            direct: RefCell::default(),
        })
    }

    pub fn commit(mut self) -> io::Result<()> {
        unsafe { CommitTransaction(self.handle)? };
        self.direct.get_mut().clear();
        Ok(())
    }
}

impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        for step in self.direct.get_mut().drain(..).rev() {
            let _ = step.undo();
        }
        // Closing the last handle also rolls back every uncommitted operation.
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

/// One value changed without a transaction.
struct Step<'a> {
    entry: &'a Entry,
    name: PCWSTR,
    before: Value,
    after: Value,
    /// The key itself was created for this value.
    is_new: bool,
}

impl Step<'_> {
    fn undo(self) -> io::Result<()> {
        let key = match self.entry.open_direct(KEY_QUERY_VALUE | KEY_SET_VALUE)? {
            Some(key) => key,
            None if matches!(self.before, Value::String(_)) => self.entry.create_direct()?.0,
            None => return Ok(()),
        };
        // Someone else may have written here since. Their value stays.
        if key.read(self.name)? == self.after {
            match &self.before {
                Value::String(raw) => key.write(self.name, raw)?,
                Value::Missing => key.delete(self.name)?,
                Value::Other => {}
            }
        }
        if self.is_new {
            self.entry.delete_if_empty(&key, None)?;
        }
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    /// Run the test as if Windows had shut down registry transactions.
    pub(super) static NO_TRANSACTIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The hive refuses transactions, but ordinary access still works.
fn is_refused(error: WIN32_ERROR) -> bool {
    error == ERROR_RM_NOT_ACTIVE
}

struct Key {
    raw: HKEY,
    /// Opened outside the transaction.
    is_direct: bool,
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.raw);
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

#[derive(PartialEq)]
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
                self.raw,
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
            RegSetValueExW(self.raw, name, None, REG_SZ, Some(bytes)).ok()?;
        }
        Ok(())
    }

    fn delete(&self, name: PCWSTR) -> io::Result<()> {
        unsafe { RegDeleteValueW(self.raw, name).ok()? };
        Ok(())
    }

    fn is_empty(&self) -> io::Result<bool> {
        let (mut children, mut values) = (0, 0);
        // SAFETY: both counters outlive the call.
        unsafe {
            RegQueryInfoKeyW(
                self.raw,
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
        }
        Ok(children == 0 && values == 0)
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

    fn open(&self, tx: &Transaction) -> io::Result<Option<Key>> {
        let access = KEY_QUERY_VALUE | KEY_SET_VALUE;
        #[cfg(test)]
        if NO_TRANSACTIONS.get() {
            return self.open_direct(access);
        }
        let mut raw = HKEY::default();
        // SAFETY: root is predefined. A returned key owns its handle.
        let error = unsafe {
            RegOpenKeyTransactedW(
                self.root,
                &self.name,
                None,
                access | self.view,
                &mut raw,
                tx.handle,
                None,
            )
        };
        if is_refused(error) {
            return self.open_direct(access);
        }
        opened(error, raw, false)
    }

    fn open_direct(&self, access: REG_SAM_FLAGS) -> io::Result<Option<Key>> {
        let mut raw = HKEY::default();
        // SAFETY: root is predefined. A returned key owns its handle.
        let error =
            unsafe { RegOpenKeyExW(self.root, &self.name, None, access | self.view, &mut raw) };
        opened(error, raw, true)
    }

    /// The key and whether it is new.
    fn create_direct(&self) -> io::Result<(Key, bool)> {
        let mut raw = HKEY::default();
        let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
        // SAFETY: paths are internal. A returned key owns its handle.
        unsafe {
            RegCreateKeyExW(
                self.root,
                &self.name,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_QUERY_VALUE | KEY_SET_VALUE | self.view,
                None,
                &mut raw,
                Some(&mut disposition),
            )
            .ok()?;
        }
        let key = Key {
            raw,
            is_direct: true,
        };
        Ok((key, disposition == REG_CREATED_NEW_KEY))
    }

    /// Change one value. `None` deletes it.
    fn set<'a>(
        &'a self,
        tx: &Transaction<'a>,
        key: &Key,
        name: PCWSTR,
        raw: Option<&[u16]>,
        is_new: bool,
    ) -> io::Result<()> {
        if key.is_direct {
            // Recorded first. Undoing a write that never happened changes nothing.
            tx.direct.borrow_mut().push(Step {
                entry: self,
                name,
                before: key.read(name)?,
                after: raw.map_or(Value::Missing, |raw| Value::String(raw.into())),
                is_new,
            });
        }
        match raw {
            Some(raw) => key.write(name, raw),
            None => key.delete(name),
        }
    }

    /// Leave any third-party values and subkeys in place, including the parent CLSID.
    fn delete_if_empty(&self, key: &Key, tx: Option<&Transaction>) -> io::Result<()> {
        if !key.is_empty()? {
            return Ok(());
        }
        let tx = tx.filter(|_| !key.is_direct);
        // SAFETY: paths are internal. The caller still owns the open handle.
        unsafe {
            match tx {
                Some(tx) => RegDeleteKeyTransactedW(
                    self.root,
                    &self.name,
                    self.view.0,
                    None,
                    tx.handle,
                    None,
                ),
                None => RegDeleteKeyExW(self.root, &self.name, self.view.0, None),
            }
            .ok()?;
        }
        Ok(())
    }

    pub fn binding(&self, path: &Path, ghub: &Path, expected: Option<bool>) -> io::Result<Binding> {
        let Some(key) = self.open_direct(KEY_QUERY_VALUE)? else {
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
    pub fn enable<'a>(
        &'a self,
        tx: &Transaction<'a>,
        path: &Path,
        ghub: &Path,
    ) -> io::Result<bool> {
        let Some(key) = self.open(tx)? else {
            self.create(tx, path)?;
            return Ok(false);
        };
        let current = key.read(PCWSTR::null())?;
        let original = current.path(ghub).ok_or(io::ErrorKind::AlreadyExists)?;
        if !matches!(key.read(PREVIOUS)?, Value::Missing) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        self.set(tx, &key, PREVIOUS, Some(original), false)?;
        self.set(tx, &key, PCWSTR::null(), Some(&value(path)), false)?;
        Ok(true)
    }

    pub fn create<'a>(&'a self, tx: &Transaction<'a>, path: &Path) -> io::Result<()> {
        let (key, is_new) = self.create_key(tx)?;
        // Only a newly-created key can receive data.
        if !is_new {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        self.set(tx, &key, PCWSTR::null(), Some(&value(path)), true)
    }

    /// The key and whether it is new.
    fn create_key(&self, tx: &Transaction) -> io::Result<(Key, bool)> {
        #[cfg(test)]
        if NO_TRANSACTIONS.get() {
            return self.create_direct();
        }
        let mut raw = HKEY::default();
        let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
        // SAFETY: paths are internal. A returned key owns its handle.
        let error = unsafe {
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
                tx.handle,
                None,
            )
        };
        if is_refused(error) {
            return self.create_direct();
        }
        error.ok()?;
        let key = Key {
            raw,
            is_direct: false,
        };
        Ok((key, disposition == REG_CREATED_NEW_KEY))
    }

    pub fn disable<'a>(
        &'a self,
        tx: &Transaction<'a>,
        path: &Path,
        ghub: &Path,
        expected: Option<bool>,
    ) -> io::Result<()> {
        let Some(key) = self.open(tx)? else {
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
                self.set(tx, &key, PCWSTR::null(), Some(original), false)?;
            }
            // A vendor update may have replaced just the default. In
            // that case discard our saved copy, leaving the new value.
            return self.set(tx, &key, PREVIOUS, None, false);
        }
        if !ours {
            return Ok(());
        }
        // Compare and remove in the same transaction.
        self.set(tx, &key, PCWSTR::null(), None, false)?;
        self.delete_if_empty(&key, Some(tx))
    }
}

fn opened(error: WIN32_ERROR, raw: HKEY, is_direct: bool) -> io::Result<Option<Key>> {
    if matches!(error, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
        return Ok(None);
    }
    error.ok()?;
    Ok(Some(Key { raw, is_direct }))
}

#[cfg(test)]
impl Entry {
    pub(super) fn test_read(&self, name: PCWSTR) -> Option<Vec<u16>> {
        let key = self.open_direct(KEY_QUERY_VALUE).unwrap()?;
        match key.read(name).unwrap() {
            Value::String(raw) => Some(raw),
            Value::Missing => None,
            Value::Other => panic!("unexpected registry type"),
        }
    }

    pub(super) fn test_write(&self, name: PCWSTR, raw: Option<&[u16]>) {
        assert_eq!(self.root, HKEY_CURRENT_USER);
        let tx = Transaction::new().unwrap();
        let key = self.open(&tx).unwrap().unwrap();
        self.set(&tx, &key, name, raw, false).unwrap();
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
