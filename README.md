# NGineHub

Jedno okno dla urządzeń różnych producentów. Windows x64, Rust i GPUI. Okno otwiera listę rozpoznanego sprzętu. Stałe menu prowadzi do kategorii urządzeń, wspólnego RGB, edytora 2D, Audio i ustawień. Panele integracji są na dole menu. Gdy wspólne RGB jest wyłączone, hub uruchamia obsługę sprzętu po wejściu do jego panelu.

## Uruchomienie

Zainstaluj `NGineHub-Setup-x64.exe` dla bieżącego użytkownika albo rozpakuj cały `NGineHub-portable-x64.zip` w zapisywalnym katalogu i otwórz `nginehub.exe`. Zostaw pliki obok siebie. Każdy z programów w tabeli można też uruchomić samodzielnie. Korzysta z tego samego API i kontrolek, a własne kategorie pokazuje po lewej.

| Panel | Program | Obsługa i wyniki przeglądu |
|---|---|---|
| SteelNgine | `steelngine.exe` | [SteelSeries, dźwięk, mikrofon, baterie, RGB i OLED](docs/review-steel.md) |
| HyperNgine | `hyperngine.exe` | [HyperX, mikrofony, słuchawki, myszy, klawiatury i podkładki](docs/review-hyper.md) |
| LifeNgine | `lifengine.exe` | [Logitech G, kierownice, HID++ i profile](docs/review-life.md) |
| GigaNgine | `gigabyte.exe` | [GIGABYTE i AORUS, identyfikacja płyty i GPU, podświetlenie](docs/review-gigabyte.md) |
| GainNgnie | `gainward.exe` | [Gainward i Palit, pomiary GPU, etykiety, podświetlenie](docs/review-gainward.md) |

Na stronie **Rozpoznane urządzenia** wybierz **Zarządzaj**, aby otworzyć wybrany sprzęt. **Wymagania** pokazują sposób podłączenia i potrzebne składniki. Tutaj możesz włączyć autostart integracji albo wcześniej przygotować OpenRGB bez inicjowania kontrolerów. Lista reaguje na zmiany HID w Windows. Przycisk **Odśwież** powtarza wykrywanie, także dla urządzeń podłączonych przez odbiornik.

Gdy podłączysz kilka myszy, wybierz egzemplarz na karcie lub pasku kategorii **Mysz**. Identyczne modele mają numery, np. **Rival 5 #1** i **Rival 5 #2**. Numer porządkuje bieżącą listę. O wyborze profilu decyduje klucz egzemplarza. Gdy urządzenie nie ma numeru seryjnego, zmiana portu USB może zmienić ten klucz. Kabel i odbiornik radiowy mogą pojawić się oddzielnie. HyperNgine obsługuje jednocześnie jeden mikrofon lub zestaw słuchawkowy danego modelu.

**Audio** otwiera mikser, korektor i mikrofon zgłoszone przez SteelNgine. **Ustawienia** zawierają język, źródło dźwięku dla oświetlenia i autostart poszczególnych integracji. SteelNgine i LifeNgine uruchamiają własne silniki, które po zamknięciu panelu mogą obsługiwać sprzęt w tle. HyperNgine po uruchomieniu utrzymuje ikonę w zasobniku w tym samym procesie. Zakończenie tego procesu zamyka jego okno. Przed testami sprzętowymi zamknij konkurujące aplikacje do sterowania tym samym urządzeniem. Przy kierownicy zachowaj sterowniki potrzebne do sprzężenia zwrotnego.

## Wspólne RGB

1. Wybierz **Wspólne RGB**. Na liście są fala od klawisza, fala ciągła, tęcza, skaner, oddychanie, rytm dźwięku i stały kolor. Podgląd w zwolnionym tempie korzysta z przykładowego impulsu lub symulowanego sygnału dźwiękowego.
2. Ustaw kolor, jasność i tempo. Dla sprzętu PC opcjonalnie włącz **Dołącz podzespoły PC**. Wybierz **Włącz wspólne RGB**. Późniejsze zmiany zatwierdzaj przez **Zastosuj**. Dla fali od klawisza przycisk **Test na urządzeniach** wysyła impuls od W.
3. **Wyłącz synchronizację** przywraca lokalne ustawienia programowe. Kontroler PC może zachować ostatnią klatkę. Przy przywracaniu trybu fabrycznego część myszy i podkładek wymaga odłączenia i ponownego podłączenia.

[Profil](core/runtime/src/desk/sync.rs) w `%LOCALAPPDATA%\NGineHub\desk.json` jest wspólny dla uruchomionych integracji. Hub przywraca włączony profil przy starcie. SteelNgine i HyperNgine obsługują zgodne urządzenia, w tym strefy jednokolorowe z regulacją jasności. Mikrofon może pozostać ciemny przy wyciszeniu. LifeNgine uruchamia osobno obsługę oświetlenia strefowego zgodnych urządzeń HID++. Włączenie RGB nie uruchamia obsługi kierownicy. Dostępność integracji nie gwarantuje obecności sprzętu ani reakcji diod.

Dla **Rytmu dźwięku** wybierz wyjście lub wejście Windows w ustawieniach dowolnego panelu. Domyślne jest systemowe wyjście multimedialne. Wspólny [miernik](core/runtime/src/audio.rs) odczytuje poziom sygnału podczas działania efektu, bez nagrywania próbek i bez przełączania urządzeń Windows.

### GIGABYTE i Gainward

1. Otwórz panel. Identyfikacja płyty i pomiary GPU działają niezależnie od RGB. Przy niestandardowym VBIOS możesz oznaczyć kartę zgłaszaną jako Palit jako Gainward. Oryginalny odczyt pozostaje widoczny, a etykieta nie ma wpływu na komendy.
2. Wybierz **Steruj podświetleniem**. Hub uruchamia własną, zweryfikowaną kopię OpenRGB na wolnym porcie lokalnym. Zamykanie innych programów sterujących tym samym kontrolerem ogranicza konflikty. Pierwsze użycie może pobrać około 22 MB. Wykrywanie może zresetować światła.
3. Wybierz kolor, potem **Wyślij kolor** obok właściwego kontrolera. Komunikat potwierdza wysłanie polecenia. Sprawdź diody na urządzeniu.

[Opis działania, sterowniki i ograniczenia](docs/rgb.md) zawiera też informacje o opcjonalnym PawnIO. Sam odczyt nazwy modelu nie potwierdza obsługi jego diod.

## Edytor stanowiska 2D

Wybierz **Układ 2D** w menu huba albo na pasku tytułu samodzielnego panelu. Możesz też uruchomić `nginehub.exe --layout`. Miniatura zapisanego układu znajduje się w zakładce **Wspólne RGB**.

- Na liście z lewej strony możesz włączyć klawiaturę, mysz, podkładkę, słuchawki, mikrofon, monitor, obudowę, płytę główną, kartę graficzną, RAM, wentylator, listwę LED, głośniki i kierownicę. Po wykryciu kilku myszy otwórz edytor, przesuń każdą na osobne miejsce i zapisz układ. Fala uwzględni pozycję każdej z nich. Pozostałe typy mają po jednej pozycji. Znaki + i − zmieniają widoczność na mapie. Ukrycie elementu nie odłącza sprzętu.
- Przeciągnij element lub przesuń go strzałkami. Shift zwiększa krok. Pomarańczowy uchwyt w prawym dolnym rogu zachowuje proporcje. Przytrzymaj Shift podczas przeciągania uchwytu lub użyj przycisków pod mapą, żeby zmienić szerokość i wysokość osobno. Przesunięcie obudowy przesuwa także te widoczne podzespoły, których środki znajdują się w jej obrębie.
- Użyj spacji lub **Pokaż falę**, aby zobaczyć przebieg od W przy bieżących pozycjach bez sterowania sprzętem. Edytor pozwala cofnąć ostatnie 32 zmiany przez Ctrl+Z. **Domyślny układ** można również cofnąć.
- Użyj **Zapisz układ** lub Ctrl+S. Wspólny plik `%LOCALAPPDATA%\NGineHub\layout.json` ma wersjonowany format. Aplikacja zapisuje go przez atomową podmianę. Jeśli drugie okno zmieniło układ, przed zapisem otwórz edytor ponownie.

W domyślnym układzie jedna jednostka to około 19 mm. Monitor z podstawą ma około 57 × 41 cm, a pełna klawiatura 42 × 14 cm. Obudowę widać z boku. Jako punkt odniesienia dla podzespołów posłużyły [płyta ATX Gigabyte](https://www.gigabyte.com/Motherboard/B550-GAMING-X-V2-rev-10-11-12/sp) i [karta Gainward z trzema wentylatorami](https://www.gainward.com/main/vgapro.php?id=1233&lang=en). Wymiary są przykładowe. Aktualizacja zachowuje zapisane pozycje i rozmiary. Nowe proporcje możesz sprawdzić przez **Domyślny układ** i zatwierdzić przez **Zapisz układ**.

[Model](core/runtime/src/layout.rs) operuje na powierzchni 64 × 36 w jednostkach szerokości klawisza. Współrzędne X i Y określają środek elementu. [Edytor](core/ui/src/studio.rs) i [ilustracje](core/ui/src/device_art.rs) są w bibliotece GUI. Integracje używają `Layout::point` dla współrzędnych względnych oraz `Layout::strip` dla jednowymiarowej strefy. Silniki wczytują zmiany przy używaniu efektu Biurko i sprawdzają plik najwyżej raz na sekundę. Widoczność ilustracji na mapie sama w sobie nie oznacza obsługi sterownika.

## Kod i API

- [Rdzeń](core/runtime/src/lib.rs) zawiera m.in. kolory, geometrię urządzeń, efekty, czas, IPC, obsługę OpenRGB i model OLED. [Renderer OLED](core/oled/src/lib.rs) jest oddzielną biblioteką, dzięki czemu integracje bez wyświetlacza mogą go pominąć.
- [Wspólny interfejs](core/ui/src/host.rs) tworzy okno, obsługuje nawigację, wybór języka i pojedynczą instancję. [Kontrolki](core/ui/src/widgets.rs), ikony, edytor pól, połączenie z silnikiem oraz [panel sprzętu](core/ui/src/hardware.rs) są współdzielone.
- Integracje zawierają katalogi urządzeń, protokoły i funkcje producenta. Windows obsługuje m.in. sterowniki, HID, klawiaturę, zasobnik i audio. Port linuksowy będzie wymagał zastąpienia tych części.
- [Rejestr](hub/src/main.rs) jest statyczny. Program nie wyszukuje ani nie ładuje dowolnych bibliotek użytkownika.

### Dodanie integracji

Utwórz bibliotekę Rust i mały plik `src/main.rs` w `integrations/<id>`. Dodaj pakiet do workspace oraz do `hub/Cargo.toml`. Biblioteka eksportuje `pub const INTEGRATION: ngine_ui::Integration`. Podaj unikalny identyfikator, metadane, ikonę i kolor.

1. W `devices` wymień obsługiwane kategorie. Funkcja `detect` otrzymuje [HardwareSnapshot](core/runtime/src/adapters.rs) z listą USB, kartami DXGI i identyfikacją płyty. Jedną migawkę współdzielą wszystkie integracje podczas skanowania. Zwróć `DetectedDevice` dla każdego rozpoznanego egzemplarza. Do `instance` wpisz klucz połączenia, do `shared_rgb` informację, czy sprzęt może uczestniczyć w synchronizacji.
2. [API HID](core/runtime/src/hid.rs) udostępnia ścieżki, kolekcje, zdarzenia podłączania i odłączania, otwieranie połączenia oraz wysyłanie raportów. `usb_instance_for_hid` przechodzi od interfejsu do fizycznego rodzica USB przez [drzewo urządzeń Windows](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_parent). Identyfikator wywodzi się z [identyfikatora instancji](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/device-instance-ids). Do profilu trafia skrót. Integracja dobiera kolekcję, implementuje protokół i dekoduje odpowiedzi. Przy rozłączeniu unieważnij kolejkę poleceń powiązaną z danym połączeniem.
3. Funkcja `mount` zwraca `gpui::AnyView`. Odczytaj `ngine_ui::selected_device(cx)` przy otwieraniu widoku kategorii. Korzystaj z `device_page` albo `panel_layout`, `sidebar` i `panel_page` z [biblioteki GUI](core/ui/src/widgets.rs). Pole `features` zgłasza dodatkowe strony w menu. Pole `startup` opisuje wpis autostartu, a `background` uruchamia obsługę w procesie huba. Operacje sprzętowe wykonuj poza wątkiem GPUI. Przy osobnym silniku użyj [wspólnego połączenia](core/ui/src/link.rs).
4. W `rgb` wybierz silnik, obsługę osadzoną albo kontroler OpenRGB. Korzystaj z `SyncFrame::instance_color` lub `SyncFrame::instance_point` z tym samym kluczem co w `detect`, aby zachować pozycję urządzenia na mapie.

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
