use std::{env, fs, path::Path};

#[path = "../core/resources.rs"]
mod resources;

fn main() {
    if env::var_os("CARGO_CFG_WINDOWS").is_some() {
        resources::application("NGineHub", resources::badge::Badge::Hub);
    }
    let known = |id: &String| id.len() == 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit());
    if let Some(id) = commit().filter(known) {
        println!("cargo:rustc-env=NGINE_COMMIT={id}");
    }
}

/// Zmiana, z której powstaje program, do nagłówka raportu o problemie.
/// W archiwum źródeł bez katalogu .git jej nie ma.
fn commit() -> Option<String> {
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    if let Ok(id) = env::var("GITHUB_SHA") {
        return Some(id);
    }
    let read = |name: &str| {
        let path = Path::new("../.git").join(name);
        let text = fs::read_to_string(&path).ok()?;
        // Cargo śledzi tylko istniejące pliki. Brakujący oznaczałby budowanie
        // od nowa za każdym razem.
        println!("cargo:rerun-if-changed={}", path.display());
        Some(text.trim().to_owned())
    };
    let head = read("HEAD")?;
    let Some(branch) = head.strip_prefix("ref: ") else {
        return Some(head);
    };
    // Po `git gc` gałąź jest w zbiorczym pliku, a następny commit wyjmie ją
    // stamtąd bez zmiany tego pliku. Dziennik gita rośnie zawsze.
    read("logs/HEAD");
    read(branch).or_else(|| {
        let packed = read("packed-refs")?;
        let mut lines = packed.lines().filter_map(|line| line.split_once(' '));
        let (id, _) = lines.find(|(_, name)| *name == branch)?;
        Some(id.to_owned())
    })
}
