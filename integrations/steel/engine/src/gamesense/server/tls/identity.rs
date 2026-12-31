//! Local-only server leaves for NGine, never a CA. One is for `localhost`, the
//! other only for `chromasdk.io`, which public DNS points at this computer.
//! Both keys are created here and DPAPI protected for this Windows user. This
//! module never changes OS trust. See `ngine_core::game::chroma::trust`.
use super::*;
use ngine_core::dpapi;
use rcgen::{CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair};
use rustls::{
    crypto::CryptoProvider,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    server::{ClientHello, ResolvesServerCert},
    sign::CertifiedKey,
};
use tempfile::NamedTempFile;
use time::OffsetDateTime;
use zeroize::Zeroizing;

const PRIVATE: &str = "identity.dpapi";
pub(super) const PUBLIC: &str = "chroma.pem";

/// Each client gets the leaf of the name it asked for. Clients connecting by
/// address send no name.
#[derive(Debug)]
struct Leaves {
    local: Arc<CertifiedKey>,
    chroma: Option<Arc<CertifiedKey>>,
}

impl ResolvesServerCert for Leaves {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        match hello.server_name() {
            None => Some(self.local.clone()),
            Some(name) if name.eq_ignore_ascii_case("localhost") => Some(self.local.clone()),
            Some(name) if name.eq_ignore_ascii_case(trust::HOST) => self.chroma.clone(),
            Some(_) => None,
        }
    }
}

pub(super) fn load() -> Result<Arc<ServerConfig>> {
    open(&trust::folder()?)
}

fn generate(name: &str, hosts: &[&str], days: i64) -> Result<Vec<u8>> {
    let hosts: Vec<_> = hosts.iter().map(|&host| host.to_owned()).collect();
    let mut params = CertificateParams::new(hosts)?;
    params.distinguished_name = DistinguishedName::new();
    params.distinguished_name.push(DnType::CommonName, name);
    params.is_ca = IsCa::ExplicitNoCa;
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let now = OffsetDateTime::now_utc();
    params.not_before = now - time::Duration::days(1);
    params.not_after = now + time::Duration::days(days);
    let key = KeyPair::generate()?;
    let leaf = params.self_signed(&key)?;
    let mut pem = Zeroizing::new(leaf.pem());
    pem.push_str(&Zeroizing::new(key.serialize_pem()));
    Ok(dpapi::protect(pem.as_bytes())?)
}

fn save(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let mut tmp = NamedTempFile::new_in(path.parent().context("missing identity folder")?)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    if replace {
        tmp.persist(path)?;
    } else if let Err(e) = tmp.persist_noclobber(path)
        && e.error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    ensure!(file.metadata()?.len() <= 65536, "oversized identity");
    let mut encoded = Vec::new();
    file.take(65536).read_to_end(&mut encoded)?;
    Ok(encoded)
}

fn unseal(encoded: &[u8], provider: &CryptoProvider) -> Result<CertifiedKey> {
    let pem = Zeroizing::new(dpapi::unprotect(encoded)?);
    let cert = CertificateDer::from_pem_slice(&pem)?;
    let key = PrivateKeyDer::from_pem_slice(&pem)?;
    Ok(CertifiedKey::from_der(vec![cert], key, provider)?)
}

/// Only the X.509 leaf is ever written here. The decrypted key must not be.
fn publish(path: &Path, bytes: &[u8]) -> Result<()> {
    if !fs::read(path).is_ok_and(|v| v == bytes) {
        save(path, bytes, true)?;
    }
    Ok(())
}

fn local(dir: &Path, provider: &CryptoProvider) -> Result<CertifiedKey> {
    let path = dir.join(PRIVATE);
    if !path.try_exists()? {
        let sealed = generate("NGineHub Game RGB", &["localhost", "127.0.0.1"], 730)?;
        save(&path, &sealed, false)?;
    }
    let leaf = unseal(&read(&path)?, provider)?;
    let pem = pem::encode(&pem::Pem::new("CERTIFICATE", leaf.cert[0].as_ref()));
    publish(&dir.join(PUBLIC), pem.as_bytes())?;
    Ok(leaf)
}

/// A damaged or expired leaf is replaced. Windows does not trust the new one
/// until the user agrees again, which the panel shows.
fn chroma(dir: &Path, provider: &CryptoProvider) -> Result<CertifiedKey> {
    let path = dir.join(trust::PRIVATE);
    let current = if path.try_exists()? {
        unseal(&read(&path)?, provider)
            .ok()
            .filter(|leaf| trust::usable(&leaf.cert[0]))
    } else {
        None
    };
    let leaf = match current {
        Some(leaf) => leaf,
        None => {
            let sealed = generate(trust::NAME, &[trust::HOST], 1825)?;
            let leaf = unseal(&sealed, provider)?;
            ensure!(trust::usable(&leaf.cert[0]), "unexpected certificate");
            save(&path, &sealed, true)?;
            leaf
        }
    };
    publish(&dir.join(trust::PUBLIC), &leaf.cert[0])?;
    Ok(leaf)
}

pub(super) fn open(dir: &Path) -> Result<Arc<ServerConfig>> {
    fs::create_dir_all(dir)?;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let leaves = Leaves {
        local: Arc::new(local(dir, &provider)?),
        chroma: match chroma(dir, &provider) {
            Ok(leaf) => Some(Arc::new(leaf)),
            Err(_) => {
                ngine_core::trace::error("Chroma TLS", "chromasdk.io identity unavailable");
                None
            }
        },
    };
    let tls = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(leaves));
    Ok(Arc::new(tls))
}
