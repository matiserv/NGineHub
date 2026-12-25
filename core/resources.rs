//! Wspólne zasoby Windows dla paneli i silników. Ten moduł włączają build.rs.
use std::{env, fs, path::Path};

#[path = "runtime/src/ico.rs"]
mod ico;

pub fn embed(product: &str, render: impl Fn(u32) -> Vec<u8>) {
    // Rust śledzi moduły dołączone przez #[path] jako zależności build.rs.
    println!("cargo:rerun-if-changed=build.rs");

    let out = env::var_os("OUT_DIR").unwrap();
    let icon_path = Path::new(&out).join("app.ico");
    fs::write(&icon_path, ico::encode(render)).unwrap();

    // GPUI odczytuje ikonę okna z zasobu nr 1.
    let rc = Path::new(&out).join("app.rc");
    let ico = icon_path.to_string_lossy().replace('\\', "/");
    let package = env!("CARGO_PKG_NAME");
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
    let result = embed_resource::compile(&rc, embed_resource::NONE);
    if engine {
        result.manifest_optional().unwrap();
    } else {
        result.manifest_required().unwrap();
    }
}

/// Znak huba i integracji bez własnego rysunku. Prawy górny kafelek ma kolor marki.
#[allow(dead_code)]
pub fn grid(size: u32, accent: u32) -> Vec<u8> {
    let [_, r, g, b] = accent.to_be_bytes();
    let rounded = |x: f32, y: f32, half: f32, radius: f32| {
        let edge = |delta: f32| (delta.abs() - half + radius).max(0.0);
        edge(x).hypot(edge(y)) <= radius
    };
    let mut image = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        for col in 0..size {
            let mut sum = [0u32; 3];
            let mut hits = 0u32;
            for sample in 0..16 {
                let center = |p: u32, offset: u32| {
                    (p as f32 + (offset as f32 + 0.5) / 4.0) / size as f32 - 0.5
                };
                let x = center(col, sample % 4);
                let y = center(row, sample / 4);
                if !rounded(x, y, 0.48, 0.16) {
                    continue;
                }
                let color = if !rounded(x.abs() - 0.16, y.abs() - 0.16, 0.125, 0.04) {
                    [23, 25, 30]
                } else if x > 0.0 && y < 0.0 {
                    [r, g, b]
                } else {
                    [238, 241, 247]
                };
                hits += 1;
                for (total, part) in sum.iter_mut().zip(color) {
                    *total += u32::from(part);
                }
            }
            image.extend(sum.map(|value| (value / hits.max(1)) as u8));
            image.push((hits * 255 / 16) as u8);
        }
    }
    image
}
