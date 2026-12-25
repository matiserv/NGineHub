//! Zapisuje ikonę programu jako wielorozmiarowy plik ICO.

fn main() -> std::io::Result<()> {
    let path = std::env::args().nth(1).expect("podaj ścieżkę pliku .ico");
    let bytes = ngine_core::ico::encode(|size| lifengine_core::icon::rgba(size, true));
    std::fs::write(path, bytes)
}
