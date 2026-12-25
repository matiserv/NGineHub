# Licencje w wydaniu Windows

Z katalogu repozytorium uruchom w PowerShell z Cargo i Pythonem 3.11 lub nowszym na `PATH`.

```powershell
.\scripts\notices.ps1 -Out (Join-Path $PWD 'target\THIRD-PARTY-NOTICES.txt')
```

Dołącz wygenerowany plik do wydania. Skrypt odczytuje `cargo metadata --locked --filter-platform x86_64-pc-windows-msvc` i kopie źródeł wskazane przez Cargo. Uwzględnia cały obszar roboczy wraz z zależnościami narzędzi i testów. Liczba wpisów może więc przekraczać liczbę bibliotek w pliku EXE. Identyczne teksty mają wspólny numer. Nieznana licencja, brak tekstu bez opisanego wyjątku albo zmiana modelu zatrzymuje generowanie.

## Co zawiera wydanie

| Składnik | Źródło i warunki |
|---|---|
| Rust i biblioteki | [Biblioteka standardowa](https://rustc-dev-guide.rust-lang.org/licenses.html) korzysta zasadniczo z MIT lub Apache-2.0. Informacje o poszczególnych pakietach pochodzą z manifestów i plików licencji. Dla `regex-syntax` dołączamy też licencję tabel Unicode. |
| Filtr głosu | [DeepFilterNet](https://github.com/Rikorose/DeepFilterNet/blob/7b14b895fe7fc42cab72b4a4c1e49c982bd6404b/README.md#license) udostępnia kod i wagi na MIT lub Apache-2.0. Skrypt sprawdza rewizję, aktywny wariant `default-model-ll` i SHA-256 archiwum `DeepFilterNet3_ll_onnx.tar.gz`. |
| Ekrany OLED | Dziewięć odmian bitmapowych pochodzi z [X.Org przez embedded-graphics](https://github.com/embedded-graphics/embedded-graphics/tree/master/fonts/src). Skrypt odczytuje deklaracje domeny publicznej z nagłówków BDF. Segoe UI, Bahnschrift, Consolas i Impact są odczytywane na komputerze użytkownika zgodnie z [zasadami Microsoftu](https://learn.microsoft.com/en-us/typography/fonts/font-faq). Plików czcionek systemowych nie dołączamy. |
| Dane urządzeń i import | Opisy myszy SteelSeries pochodzą z [rivalcfg na WTFPL v2](https://github.com/flozz/rivalcfg/blob/master/LICENSE). [SQLite](https://sqlite.org/copyright.html) wbudowane w `libsqlite3-sys` jest w domenie publicznej. |

## Wyjątki i ograniczenia

- Archiwa AccessKit, `embedded-graphics-core`, `lyon_geom`, `lyon_path`, `profiling`, `profiling-procmacros` i `svg_fmt` nie zawierają tekstów licencji. Z dwóch dostępnych wariantów wybieramy Apache-2.0. Standardowe teksty Apache-2.0 i MIT pochodzą z zablokowanej wersji `anyhow`.
- Dla `taffy 0.16.1` uzupełniamy nagłówek MIT z [repozytorium Taffy](https://github.com/DioxusLabs/taffy/blob/main/LICENSE). [seahash 4.1.0](https://docs.rs/crate/seahash/4.1.0/source/Cargo.toml) podaje MIT i autorów w manifeście. Paczka nie zawiera odrębnej noty copyright, więc przy tekście MIT podajemy autorów z manifestu.
- Weryfikacja obejmuje deklaracje Cargo i opisane zasoby. Nowe pliki zewnętrzne oraz zmiany licencji w kodzie natywnym wymagają przeglądu przed wydaniem. Wyłączenie funkcji w GUI nie usuwa jej zależności z binariów.
- VB-CABLE, NVIDIA Audio Effects SDK z modelami, OpenRGB i narzędzia producentów pozostają poza paczką. OpenRGB jest pobierany przy włączaniu sterowania, a PawnIO dopiero po odrębnej zgodzie. Oba programy pochodzą z serwerów ich wydawców. [Szczegóły](rgb.md).
