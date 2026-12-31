//! Windows trust for the local `chromasdk.io` endpoint. The public DNS record
//! of that name is 127.0.0.1, so clients using it always reach this computer.
//! Only a server leaf for this single name is ever accepted. It is not a CA and
//! cannot vouch for another site. The key is created on this computer and stays
//! in the DPAPI file. Windows asks the user before every change of its store.
use anyhow::{Context, Result, ensure};
use std::{ffi::c_void, fs, path::PathBuf, ptr};
use windows::{
    Win32::{Foundation::ERROR_CANCELLED, Security::Cryptography::*},
    core::{HRESULT, HSTRING, PWSTR, w},
};

pub const HOST: &str = "chromasdk.io";
/// Subject of the certificate, also shown by Windows in its question.
pub const NAME: &str = "NGineHub Chroma (chromasdk.io)";
pub const PRIVATE: &str = "chromasdk.dpapi";
pub const PUBLIC: &str = "chromasdk.cer";

const DNS_NAME: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The server has not created a certificate yet.
    Missing,
    Untrusted,
    Trusted,
}

pub fn folder() -> Result<PathBuf> {
    Ok(std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|root| root.is_absolute())
        .context("missing local profile")?
        .join("NGineHub")
        .join("game-rgb"))
}

fn public() -> Result<Option<Vec<u8>>> {
    let path = folder()?.join(PUBLIC);
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(fs::metadata(&path)?.len() <= 65536, "oversized certificate");
    let leaf = fs::read(path)?;
    inspect(&leaf)?;
    Ok(Some(leaf))
}

/// The same verdict a Windows TLS client reaches for `chromasdk.io`.
pub fn status() -> Result<Status> {
    Ok(match public()? {
        None => Status::Missing,
        Some(leaf) if accepted(&leaf, HOST, None)? => Status::Trusted,
        Some(_) => Status::Untrusted,
    })
}

/// Blocks on the Windows confirmation. `false` means that the user declined.
pub fn enable() -> Result<bool> {
    let leaf = public()?.context("missing certificate")?;
    let store = Store::root()?;
    confirmed(unsafe {
        CertAddEncodedCertificateToStore(
            Some(store.0),
            X509_ASN_ENCODING,
            &leaf,
            CERT_STORE_ADD_USE_EXISTING,
            None,
        )
    })
}

/// Removes every certificate that NGine has added, also from earlier keys.
pub fn disable() -> Result<bool> {
    let store = Store::root()?;
    for leaf in store.ours() {
        // Deleting always consumes the context, also after an error.
        if !confirmed(unsafe { CertDeleteCertificateFromStore(leaf.release()) })? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Uninstall. The key goes first, so a declined question leaves nothing usable.
pub fn forget() -> Result<bool> {
    let dir = folder()?;
    for name in [PRIVATE, PUBLIC] {
        match fs::remove_file(dir.join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    disable()
}

fn confirmed(result: windows::core::Result<()>) -> Result<bool> {
    match result {
        Ok(()) => Ok(true),
        Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

struct Store(HCERTSTORE);

impl Store {
    /// Roots of the current user. Needs no administrator and affects no one else.
    fn root() -> Result<Self> {
        let store = unsafe {
            CertOpenStore(
                CERT_STORE_PROV_SYSTEM_W,
                CERT_QUERY_ENCODING_TYPE(0),
                None,
                CERT_OPEN_STORE_FLAGS(CERT_SYSTEM_STORE_CURRENT_USER),
                Some(w!("Root").as_ptr().cast()),
            )
        }?;
        Ok(Self(store))
    }

    fn ours(&self) -> Vec<Leaf> {
        let name = HSTRING::from(NAME);
        let mut found = Vec::new();
        let mut last: *const CERT_CONTEXT = ptr::null();
        loop {
            // Each call frees the previous context, so the list keeps duplicates.
            last = unsafe {
                CertFindCertificateInStore(
                    self.0,
                    X509_ASN_ENCODING,
                    0,
                    CERT_FIND_SUBJECT_STR_W,
                    Some(name.as_ptr().cast()),
                    (!last.is_null()).then_some(last),
                )
            };
            if last.is_null() {
                return found;
            }
            let leaf = Leaf(unsafe { CertDuplicateCertificateContext(Some(last)) });
            if leaf.check().is_ok() {
                found.push(leaf);
            }
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let _ = unsafe { CertCloseStore(Some(self.0), 0) };
    }
}

struct Leaf(*const CERT_CONTEXT);

impl Leaf {
    fn new(der: &[u8]) -> Result<Self> {
        let context = unsafe { CertCreateCertificateContext(X509_ASN_ENCODING, der) };
        ensure!(!context.is_null(), "invalid certificate");
        Ok(Self(context))
    }

    fn release(self) -> *const CERT_CONTEXT {
        let context = self.0;
        std::mem::forget(self);
        context
    }

    fn extension(&self, id: windows::core::PCSTR) -> Result<&[u8]> {
        // SAFETY: the context owns its CERT_INFO, extension array and values.
        unsafe {
            let info = &*(*self.0).pCertInfo;
            ensure!(info.cExtension != 0, "missing extension");
            let all = std::slice::from_raw_parts(info.rgExtension, info.cExtension as usize);
            let found = CertFindExtension(id, all);
            ensure!(!found.is_null(), "missing extension");
            let value = (*found).Value;
            Ok(std::slice::from_raw_parts(
                value.pbData,
                value.cbData as usize,
            ))
        }
    }

    /// Refuses anything broader than a server certificate for one host.
    fn check(&self) -> Result<()> {
        let raw = decode(
            X509_BASIC_CONSTRAINTS2,
            self.extension(szOID_BASIC_CONSTRAINTS2)?,
        )?;
        // SAFETY: decode returns an aligned buffer laid out for the named type.
        let basic = unsafe { &*raw.as_ptr().cast::<CERT_BASIC_CONSTRAINTS2_INFO>() };
        ensure!(!basic.fCA.as_bool(), "certificate authority");

        let raw = decode(
            X509_ALTERNATE_NAME,
            self.extension(szOID_SUBJECT_ALT_NAME2)?,
        )?;
        let dns = unsafe {
            let names = &*raw.as_ptr().cast::<CERT_ALT_NAME_INFO>();
            ensure!(names.cAltEntry == 1, "unexpected names");
            let entry = &*names.rgAltEntry;
            ensure!(entry.dwAltNameChoice == DNS_NAME, "unexpected name");
            entry.Anonymous.pwszDNSName.to_string()?
        };
        ensure!(dns == HOST, "unexpected host");

        let raw = decode(
            X509_ENHANCED_KEY_USAGE,
            self.extension(szOID_ENHANCED_KEY_USAGE)?,
        )?;
        let usage = unsafe {
            let usage = &*raw.as_ptr().cast::<CTL_USAGE>();
            ensure!(usage.cUsageIdentifier == 1, "unexpected usage");
            (*usage.rgpszUsageIdentifier).to_string()?
        };
        ensure!(
            usage == unsafe { szOID_PKIX_KP_SERVER_AUTH.to_string()? },
            "unexpected usage"
        );
        Ok(())
    }
}

impl Drop for Leaf {
    fn drop(&mut self) {
        let _ = unsafe { CertFreeCertificateContext(Some(self.0)) };
    }
}

fn decode(kind: windows::core::PCSTR, bytes: &[u8]) -> Result<Vec<u64>> {
    let mut size = 0;
    unsafe {
        CryptDecodeObjectEx(X509_ASN_ENCODING, kind, bytes, 0, None, None, &mut size)?;
        let mut out = vec![0_u64; (size as usize).div_ceil(8)];
        CryptDecodeObjectEx(
            X509_ASN_ENCODING,
            kind,
            bytes,
            0,
            None,
            Some(out.as_mut_ptr().cast::<c_void>()),
            &mut size,
        )?;
        Ok(out)
    }
}

/// Checks the shape of a leaf. Expired ones pass, so they can still be removed.
pub fn inspect(der: &[u8]) -> Result<()> {
    Leaf::new(der)?.check()
}

/// Whether the server can keep using this leaf.
pub fn usable(der: &[u8]) -> bool {
    Leaf::new(der).is_ok_and(|leaf| {
        leaf.check().is_ok() && unsafe { CertVerifyTimeValidity(None, (*leaf.0).pCertInfo) } == 0
    })
}

struct Engine(HCERTCHAINENGINE);

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { CertFreeCertificateChainEngine(Some(self.0)) };
    }
}

struct Chain(*mut CERT_CHAIN_CONTEXT);

impl Drop for Chain {
    fn drop(&mut self) {
        unsafe { CertFreeCertificateChain(self.0) };
    }
}

/// Chain and host name policy of Windows. `only` replaces the system roots, so
/// tests can ask the same question without touching the user's store.
fn accepted(der: &[u8], host: &str, only: Option<&Store>) -> Result<bool> {
    let leaf = Leaf::new(der)?;
    let mut host = HSTRING::from(host).to_vec();
    host.push(0);
    unsafe {
        // A fresh engine sees a change made a moment ago.
        let config = CERT_CHAIN_ENGINE_CONFIG {
            cbSize: size_of::<CERT_CHAIN_ENGINE_CONFIG>() as u32,
            hExclusiveRoot: only.map(|s| s.0).unwrap_or_default(),
            ..Default::default()
        };
        let mut engine = Engine(Default::default());
        CertCreateCertificateChainEngine(&config, &mut engine.0)?;
        let para = CERT_CHAIN_PARA {
            cbSize: size_of::<CERT_CHAIN_PARA>() as u32,
            ..Default::default()
        };
        let mut chain = Chain(ptr::null_mut());
        // Never go online for a certificate made on this computer.
        CertGetCertificateChain(
            Some(engine.0),
            leaf.0,
            None,
            None,
            &para,
            CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL | CERT_CHAIN_DISABLE_AUTH_ROOT_AUTO_UPDATE,
            None,
            &mut chain.0,
        )?;
        let mut https = HTTPSPolicyCallbackData {
            dwAuthType: AUTHTYPE_SERVER,
            pwszServerName: PWSTR(host.as_mut_ptr()),
            ..Default::default()
        };
        https.Anonymous.cbSize = size_of::<HTTPSPolicyCallbackData>() as u32;
        let policy = CERT_CHAIN_POLICY_PARA {
            cbSize: size_of::<CERT_CHAIN_POLICY_PARA>() as u32,
            pvExtraPolicyPara: ptr::from_mut(&mut https).cast(),
            ..Default::default()
        };
        let mut verdict = CERT_CHAIN_POLICY_STATUS {
            cbSize: size_of::<CERT_CHAIN_POLICY_STATUS>() as u32,
            ..Default::default()
        };
        ensure!(
            CertVerifyCertificateChainPolicy(CERT_CHAIN_POLICY_SSL, chain.0, &policy, &mut verdict)
                .as_bool(),
            "policy check failed"
        );
        Ok(verdict.dwError == 0)
    }
}

/// Test helper for the server crate. The root lives only in memory.
#[doc(hidden)]
pub fn accepted_with_root(der: &[u8], host: &str, root: Option<&[u8]>) -> Result<bool> {
    let store = Store(unsafe {
        CertOpenStore(
            CERT_STORE_PROV_MEMORY,
            CERT_QUERY_ENCODING_TYPE(0),
            None,
            CERT_OPEN_STORE_FLAGS(0),
            None,
        )
    }?);
    if let Some(root) = root {
        unsafe {
            CertAddEncodedCertificateToStore(
                Some(store.0),
                X509_ASN_ENCODING,
                root,
                CERT_STORE_ADD_NEW,
                None,
            )
        }?;
    }
    accepted(der, host, Some(&store))
}
