//! Wspólne zasoby Windows dla paneli i silników. Ten moduł włączają build.rs.
use std::{env, fs, path::Path};

#[path = "runtime/src/ico.rs"]
mod ico;

pub fn embed(product: &str, render: impl Fn(u32) -> Vec<u8>) {
    prepare(product, None, render);
}

/// `file` wskazuje jeden z wielu programów tego samego pakietu.
fn prepare(product: &str, file: Option<&str>, render: impl Fn(u32) -> Vec<u8>) {
    // Rust śledzi moduły dołączone przez #[path] jako zależności build.rs.
    println!("cargo:rerun-if-changed=build.rs");

    let out = env::var_os("OUT_DIR").unwrap();
    let name = file.unwrap_or("app");
    let icon_path = Path::new(&out).join(format!("{name}.ico"));
    fs::write(&icon_path, ico::encode(render)).unwrap();

    // GPUI odczytuje ikonę okna z zasobu nr 1.
    let rc = Path::new(&out).join(format!("{name}.rc"));
    let ico = icon_path.to_string_lossy().replace('\\', "/");
    let package = file.unwrap_or(env!("CARGO_PKG_NAME"));
    let version = env!("CARGO_PKG_VERSION");
    let numbers = format!("{},0", version.replace('.', ","));
    let engine = package.ends_with("-engine");
    let description = if engine {
        format!("{product}: silnik")
    } else {
        product.to_owned()
    };
    let info = format!(
        r#"1 ICON "{ico}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041504B0"
    BEGIN
      VALUE "FileDescription", "{description}"
      VALUE "ProductName", "{product}"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "{package}.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x415, 1200
  END
END
"#
    );
    fs::write(&rc, info).unwrap();
    let result = match file {
        Some(file) => embed_resource::compile_for(&rc, [file], embed_resource::NONE),
        None => embed_resource::compile(&rc, embed_resource::NONE),
    };
    if engine {
        result.manifest_optional().unwrap();
    } else {
        result.manifest_required().unwrap();
    }
}

#[allow(dead_code)]
#[path = "runtime/src/badge.rs"]
pub mod badge;

#[allow(dead_code)]
pub fn application(product: &str, icon: badge::Badge) {
    embed(product, |size| icon.rgba(size, true, false));
}

#[allow(dead_code)]
pub fn launcher(file: &str, product: &str, icon: badge::Badge) {
    prepare(product, Some(file), |size| icon.rgba(size, true, false));
}
