# Licencje NGineHub

## Kod projektu

[Mozilla Public License 2.0](../LICENSE) obejmuje kod NGineHub w tym repozytorium, w tym rdzeń, interfejs, narzędzia wydania i oficjalne integracje SteelNgine, HyperNgine, LifeNgine, GigaNgine, GainNgnie, RazeNGine, AsuNgine, CorsNgine, GeneNgine, DarkNgine, NubiNgine, MystNgine, CoolNgine, RocNgine, WootNgine, QmkNgine, EndoNgine, AimNgine oraz LumiNgine. Wyjątki dla SDK opisano poniżej. Zewnętrzne biblioteki i zasoby zachowują własne licencje.

[Licencja MIT](../sdk/LICENSE) obejmuje następujące części projektu.

| SDK | Pliki |
| --- | --- |
| Integracje zewnętrzne | [Dokumentacja](../sdk/README.md), skrypty w [sdk/](../sdk/) oraz przykłady [Sample Light](../sdk/sample-light/), [Sample Mouse](../sdk/sample-mouse/) i [Sample Device](../sdk/sample-device/) |
| Efekty RGB | [Opis i przykłady](../sdk/rgb-effect/) |
| Lokalne API | [Klient Pythona, przykład i testy](../sdk/hub-api/) oraz [dokumentacja](api.md) |
| ChatMix | [Dokumentacja](chatmix.md), [klient Pythona](../examples/chatmix.py), [jego testy](../examples/test_chatmix.py), [protokół](../core/runtime/src/chatmix.rs) oraz [klient wiersza poleceń](../integrations/steel/engine/src/chatmix_cli.rs) |
| OLED | [Protokół i serwer](../core/runtime/src/oled_sdk.rs) oraz [klient Pythona, przykład, testy i dokumentacja](../sdk/oled/) |
| ChatMix i OLED | [Wspólny transport przez potoki nazwane Windows](../core/runtime/src/sdk_pipe.rs) |
| Game RGB | [Klient Pythona, przykład, testy i dokumentacja](../sdk/game-rgb/) |

W manifestach Cargo pakietów `ngine-core` i `steelngine-engine` zapis `MPL-2.0 AND MIT` odzwierciedla różne licencje poszczególnych plików. [Obsługa miksera w SteelNgine](../integrations/steel/engine/src/chatmix.rs) i [obsługa zewnętrznych procesów w hubie](../core/runtime/src/extensions.rs) pozostają na MPL-2.0. Autorzy niezależnych integracji wybierają własne licencje. Przy rozpowszechnianiu kopii kodu SDK lub jego istotnej części zachowaj notę praw autorskich i treść MIT.

## Wydania Windows

W zakładce **Ustawienia → O programie** znajdziesz numer wersji, odnośnik do repozytorium i pełne teksty obu licencji. Przycisk **Otwórz wykaz** otwiera plik z licencjami zależności. Jeśli brakuje go obok programu, w tym miejscu pojawia się odnośnik do dokumentacji na GitHubie.

W instalatorze i wersji przenośnej plik `THIRD-PARTY-NOTICES.txt` zawiera także licencje projektu i adres źródeł. Dla oficjalnego wydania źródła są dostępne w [repozytorium NGineHub](https://github.com/matiserv/NGineHub) pod tagiem `vX.Y.Z` odpowiadającym wersji programu. Jeśli rozpowszechniasz zmieniony program, udostępnij odbiorcom źródła plików objętych MPL-2.0 z wprowadzonymi zmianami i wskaż im, gdzie je pobrać.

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
| Dane urządzeń i import | Opisy myszy SteelSeries pochodzą z [rivalcfg na WTFPL v2](https://github.com/flozz/rivalcfg/blob/master/LICENSE). Tabela klawiszy Genesis Thor 303 pochodzi z [Genesis-Thor-303-TKL-Linux na MIT](../integrations/genesis/data/thor303-LICENSE.txt), a tabele przełączników magnetycznych SteelSeries z [steelmc na MIT](../integrations/steel/core/data/switches-LICENSE.txt). [SQLite](https://sqlite.org/copyright.html) wbudowane w `libsqlite3-sys` jest w domenie publicznej. |

## Wyjątki i ograniczenia

- Archiwa AccessKit, `embedded-graphics-core`, `lyon_geom`, `lyon_path`, `profiling`, `profiling-procmacros` i `svg_fmt` nie zawierają tekstów licencji. Z dwóch dostępnych wariantów wybieramy Apache-2.0. Standardowe teksty Apache-2.0 i MIT pochodzą z zablokowanej wersji `anyhow`.
- Dla `taffy 0.16.1` uzupełniamy nagłówek MIT z [repozytorium Taffy](https://github.com/DioxusLabs/taffy/blob/main/LICENSE). [seahash 4.1.0](https://docs.rs/crate/seahash/4.1.0/source/Cargo.toml) podaje MIT i autorów w manifeście. Paczka nie zawiera odrębnej noty copyright, więc przy tekście MIT podajemy autorów z manifestu.
- Weryfikacja obejmuje deklaracje Cargo i opisane zasoby. Nowe pliki zewnętrzne oraz zmiany licencji w kodzie natywnym wymagają przeglądu przed wydaniem. Wyłączenie funkcji w GUI nie usuwa jej zależności z binariów.
- VB-CABLE, NVIDIA Audio Effects SDK z modelami, OpenRGB i narzędzia producentów pozostają poza paczką. OpenRGB jest pobierany dopiero po kliknięciu **Zainstaluj OpenRGB**, a PawnIO po odrębnej zgodzie. Jeśli działa już OpenRGB użytkownika, hub korzysta z niego. Oba programy pochodzą z serwerów ich wydawców. [Szczegóły](rgb.md).
