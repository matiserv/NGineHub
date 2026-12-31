//! Hub identity is per installation and per Windows user. No system
//! certificate store or platform-wide trust setting is modified.
use super::{digest, hex, invalid};
use rcgen::{CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, KeyPair};
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
};
use std::{
    fs,
    io::{self, Write},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::Arc,
};
use zeroize::Zeroizing;

pub(super) fn directory() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("mobile-v1"))
}

pub(super) fn load(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let meta = match fs::metadata(path) {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return Err(invalid());
    }
    fs::read(path).map(Some)
}

pub(super) fn store(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(invalid)?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    crate::atomic_file::replace(tmp.into_temp_path(), path)
}

/// Nothing is enabled implicitly. Corrupt preferences never fall back to
/// binding every address or exposing the legacy HTTP interface.
pub fn configured() -> io::Result<Option<Ipv4Addr>> {
    let Some(bytes) = load(&directory()?.join("interface.json"))? else {
        return Ok(None);
    };
    let ip: Option<Ipv4Addr> = serde_json::from_slice(&bytes)?;
    ip.map_or(Ok(None), |addr| {
        super::allowed(addr)
            .then_some(Some(addr))
            .ok_or_else(invalid)
    })
}

pub fn configure(ip: Option<Ipv4Addr>) -> io::Result<()> {
    if ip.is_some_and(|addr| !super::allowed(addr)) {
        return Err(invalid());
    }
    store(
        &directory()?.join("interface.json"),
        &serde_json::to_vec(&ip)?,
    )
}

pub(super) struct Identity {
    pub config: Arc<ServerConfig>,
    pub fingerprint: String,
    #[cfg(test)]
    pub cert: CertificateDer<'static>,
}

fn issue() -> io::Result<Zeroizing<Vec<u8>>> {
    // A stable DNS SAN identifies the service across DHCP changes. Clients
    // connect to the selected IP and authenticate this exact certificate.
    let mut params =
        CertificateParams::new(vec!["nginehub.local".into()]).map_err(io::Error::other)?;
    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::CommonName, "NgineApp");
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let key = KeyPair::generate().map_err(io::Error::other)?;
    let cert = params.self_signed(&key).map_err(io::Error::other)?;
    let mut pair = Zeroizing::new(Vec::new());
    let length = u32::try_from(cert.der().len()).map_err(|_| invalid())?;
    pair.extend(length.to_be_bytes());
    pair.extend_from_slice(cert.der());
    pair.extend_from_slice(key.serialized_der());
    Ok(pair)
}

impl Identity {
    pub fn open(dir: &Path) -> io::Result<Self> {
        let file = dir.join("identity.dpapi");
        let bytes = if let Some(sealed) = load(&file)? {
            Zeroizing::new(crate::dpapi::unprotect(&sealed)?)
        } else {
            // Losing the identity must not grant an old client access to a
            // different hub after a partial backup or profile move.
            if dir.join("phones.dpapi").exists() {
                return Err(invalid());
            }
            let fresh = issue()?;
            store(&file, &crate::dpapi::protect(&fresh)?)?;
            fresh
        };
        let (header, der) = bytes.split_at_checked(4).ok_or_else(invalid)?;
        let len = u32::from_be_bytes(header.try_into().map_err(|_| invalid())?) as usize;
        let (cert, private) = der.split_at_checked(len).ok_or_else(invalid)?;
        let fingerprint = hex(&digest(cert));
        let cert = CertificateDer::from(cert.to_vec());
        let provider = rustls::crypto::aws_lc_rs::default_provider();
        let config = ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.clone()],
                PrivatePkcs8KeyDer::from(private.to_vec()).into(),
            )
            .map_err(io::Error::other)?;
        Ok(Self {
            config: Arc::new(config),
            fingerprint,
            #[cfg(test)]
            cert,
        })
    }
}
