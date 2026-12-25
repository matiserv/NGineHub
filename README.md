# NGineHub

Jedno okno dla urządzeń różnych producentów. Windows x64, Rust i GPUI. Strona startowa otwiera listę integracji. Dopiero wejście do panelu uruchamia jego obsługę. Sprawdzanie aktualizacji, demonstracja RGB oraz inicjalizacja OpenRGB są wywoływane na żądanie.

## Uruchomienie

Zainstaluj `NGineHub-Setup-x64.exe` dla bieżącego użytkownika albo rozpakuj cały `NGineHub-portable-x64.zip` w zapisywalnym katalogu i otwórz `nginehub.exe`. Zostaw pliki obok siebie. Każdy z programów w tabeli można też uruchomić samodzielnie. Wtedy ładuje to samo API i ten sam widok.

| Panel | Program | Obsługa i wyniki przeglądu |
|---|---|---|
| SteelNgine | `steelngine.exe` | [SteelSeries, dźwięk, mikrofon, baterie, RGB i OLED](docs/review-steel.md) |
| HyperNgine | `hyperngine.exe` | [HyperX, mikrofony, słuchawki, myszy, klawiatury i podkładki](docs/review-hyper.md) |
| LifeNgine | `lifengine.exe` | [Logitech G, kierownice, HID++ i profile](docs/review-life.md) |
| GigaNgine | `gigabyte.exe` | [GIGABYTE i AORUS, identyfikacja płyty i GPU, podświetlenie](docs/review-gigabyte.md) |
| GainNgnie | `gainward.exe` | [Gainward i Palit, pomiary GPU, etykiety, podświetlenie](docs/review-gainward.md) |

Przycisk NGineHub w lewym górnym rogu wraca do listy. SteelNgine i LifeNgine uruchamiają własne silniki, które po zamknięciu panelu mogą obsługiwać sprzęt w tle. HyperNgine po uruchomieniu utrzymuje ikonę w zasobniku w tym samym procesie. Zakończenie tego procesu zamyka jego okno. Przed testami sprzętowymi zamknij konkurujące aplikacje do sterowania tym samym urządzeniem. Przy kierownicy zachowaj sterowniki potrzebne do sprzężenia zwrotnego.

## Wspólne RGB

Na stronie startowej wybierz **Pokaż falę**. Podgląd korzysta z tej samej [funkcji fali](core/runtime/src/desk.rs) co urządzenia. Aby uruchomić efekt na zgodnych urządzeniach SteelSeries i HyperX, wybierz **Biurko** na obu i ustaw ten sam kolor. Klawisz W jest punktem startowym przykładowego impulsu. W domyślnym układzie mysz jest po prawej stronie. Pozycje stref na urządzeniach z jednym paskiem są przybliżone.

Oba silniki odczytują stan klawiszy w Windows i obliczają odległość od naciśnięcia we wspólnym układzie. Opóźnienie zależy od próbkowania i kontrolera. Nie ma gwarancji zgodności klatka w klatkę. LifeNgine zachowuje tryby sprzętowe. GigaNgine i GainNgnie wysyłają statyczny kolor całego wybranego kontrolera.

### GIGABYTE i Gainward

1. Otwórz panel. Identyfikacja płyty i pomiary GPU działają niezależnie od RGB. Przy niestandardowym VBIOS możesz oznaczyć kartę zgłaszaną jako Palit jako Gainward. Oryginalny odczyt pozostaje widoczny, a etykieta nie ma wpływu na komendy.
2. Wybierz **Steruj podświetleniem**. Operacja inicjuje kontrolery i na niektórych płytach może zresetować światła. Hub wykorzysta działający lokalny serwer albo sam pobierze i sprawdzi [OpenRGB 1.1](https://openrgb.org/releases.html) oraz uruchomi go w tle. Kolejne uruchomienia działają bez pobierania, jeśli lokalna kopia jest poprawna.
3. Wybierz kolor, potem **Wyślij kolor** obok właściwego kontrolera. Komunikat potwierdza wysłanie polecenia. Sprawdź diody na urządzeniu.

[Opis działania, sterowniki i ograniczenia](docs/rgb.md) zawiera też informacje o opcjonalnym PawnIO. Sam odczyt nazwy modelu nie potwierdza obsługi jego diod.

## Edytor stanowiska 2D

Przycisk **Układ 2D** w pasku tytułu otwiera ten sam edytor w hubie i w każdym panelu samodzielnym. Możesz też uruchomić `nginehub.exe --layout`. Ekran startowy pokazuje miniaturę zapisanego układu.

- Na liście z lewej strony możesz włączyć klawiaturę, mysz, podkładkę, słuchawki, mikrofon, monitor, obudowę, płytę główną, kartę graficzną, RAM, wentylator, listwę LED, głośniki i kierownicę. Każdy typ ma na razie jedną pozycję. Znaki + i − zmieniają widoczność na mapie. Ukrycie elementu nie odłącza sprzętu.
- Przeciągnij element lub przesuń go strzałkami. Shift zwiększa krok. Pomarańczowy uchwyt w prawym dolnym rogu zmienia rozmiar. Przesunięcie obudowy przesuwa także te widoczne podzespoły, których środki znajdują się w jej obrębie.
- Użyj spacji lub **Pokaż falę**, aby zobaczyć przebieg od W przy bieżących pozycjach bez sterowania sprzętem. Edytor pozwala cofnąć ostatnie 32 zmiany przez Ctrl+Z. **Domyślny układ** można również cofnąć.
- Użyj **Zapisz układ** lub Ctrl+S. Wspólny plik `%LOCALAPPDATA%\NGineHub\layout.json` ma wersjonowany format. Aplikacja zapisuje go przez atomową podmianę. Jeśli drugie okno zmieniło układ, przed zapisem otwórz edytor ponownie.

[Model](core/runtime/src/layout.rs) operuje na powierzchni 64 × 36 w jednostkach szerokości klawisza. Współrzędne X i Y określają środek elementu. [Edytor](core/ui/src/studio.rs) i [ilustracje](core/ui/src/device_art.rs) są w bibliotece GUI. Integracje używają `Layout::point` dla współrzędnych względnych oraz `Layout::strip` dla jednowymiarowej strefy. Silniki wczytują zmiany przy używaniu efektu Biurko i sprawdzają plik najwyżej raz na sekundę. Widoczność ilustracji na mapie sama w sobie nie oznacza obsługi sterownika.

## Kod i API

- [Rdzeń](core/runtime/src/lib.rs) zawiera m.in. kolory, geometrię urządzeń, efekty, czas, IPC, obsługę OpenRGB i model OLED. [Renderer OLED](core/oled/src/lib.rs) jest oddzielną biblioteką, dzięki czemu integracje bez wyświetlacza mogą go pominąć.
- [Wspólny interfejs](core/ui/src/host.rs) tworzy okno, obsługuje nawigację, wybór języka i pojedynczą instancję. [Kontrolki](core/ui/src/widgets.rs), ikony, edytor pól, połączenie z silnikiem oraz [panel sprzętu](core/ui/src/hardware.rs) są współdzielone.
- Integracje zawierają katalogi urządzeń, protokoły i funkcje producenta. Windows obsługuje m.in. sterowniki, HID, klawiaturę, zasobnik i audio. Port linuksowy będzie wymagał zastąpienia tych części.
- [Rejestr](hub/src/main.rs) jest statyczny. Program nie wyszukuje ani nie ładuje dowolnych bibliotek użytkownika.

### Dodanie integracji

Utwórz bibliotekę Rust i mały plik `src/main.rs` w `integrations/<id>`. Dodaj pakiet do workspace oraz do `hub/Cargo.toml`. Biblioteka eksportuje `pub const INTEGRATION: ngine_ui::Integration`. Podaj unikalny identyfikator, metadane, ikonę, kolor i funkcję `mount` zwracającą `gpui::AnyView`. Widok buduj za pomocą `ngine_ui::widgets`. Opcjonalne `background` uruchamia się raz przy pierwszym wejściu. Odczyty urządzeń wykonuj poza wątkiem GPUI. Jeśli masz osobny silnik, użyj [wspólnego połączenia](core/ui/src/link.rs).

Najmniejszym przykładem jest [GigaNgine](integrations/gigabyte/src/lib.rs). Wariant z własnym widokiem pokazuje [SteelNgine](integrations/steel/panel/src/lib.rs). W programie samodzielnym wywołaj `ngine_ui::standalone(&moja_integracja::INTEGRATION)`. Dodaj wpis do `INTEGRATIONS` w hubie oraz nazwę pliku do skryptu pakowania i NSIS.

### i18n

[Polski, angielski, niemiecki i francuski](core/runtime/i18n) mają osobne katalogi JSON o wspólnych kluczach. Korzystaj z `ngine_core::t!("hub.title")` lub `ngine_core::t!("hub.update.available", wersja)`. Kompilator sprawdza klucze i formaty. Test porównuje słowniki. `i18n::label` służy wyłącznie do tłumaczenia stałych etykiet w starszych tabelach. Identyfikatory protokołu, dane użytkownika i nazwy modeli pozostają bez zmian.

Domyślnie program używa polskiego. Wybór języka jest zapisywany w `%LOCALAPPDATA%\NGineHub\language.txt`. Osobne procesy, ikony zasobnika oraz odczytane wcześniej opisy mogą wymagać ponownego uruchomienia lub odświeżenia.

## Budowanie i testy

Wymagane są Rust stable MSVC x64, Visual Studio Build Tools z C++ i Windows SDK. Do wydania potrzebne są też Python 3.11+, PowerShell oraz NSIS 3 z `makensis.exe`. W katalogu głównym uruchom

```powershell
cargo fmt --all -- --check
cargo test --workspace --locked
.\scripts\test-languages.ps1
cargo build --workspace --release --locked
.\scripts\build-windows.ps1 -SkipBuild
```

Buduj cały workspace, żeby aplikacja znalazła silniki i biblioteki obok swojego pliku EXE. Testy oznaczone `ignore` obejmują m.in. oddzielnie dostarczane próbki i komponenty. Uruchamiaj je pojedynczo zgodnie z opisem. Weryfikacja identyfikatorów i pakietów nie zastępuje testu danego modelu oraz wersji firmware.

[GitHub Actions](.github/workflows/windows.yml) buduje wydanie Windows x64 i uruchamia testy. Nowy tag `vX.Y.Z` w `matiserv/NGineHub` musi odpowiadać wersji workspace. Taki tag uruchamia publikację instalatora, archiwum portable i sum SHA-256. Sam push gałęzi publikuje wyłącznie artefakt zadania. Zobacz [aktualizator](docs/updates.md) i [licencje dystrybucji](docs/licenses.md).
