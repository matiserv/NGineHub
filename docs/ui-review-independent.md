# NGineHub. Przegląd integracji, nawigacji i ekranów

## Zakres i niezależność

Przejrzałem rejestr huba, wszystkie wejścia programów marek, współdzielone API paneli, ścieżki otwierania ekranu oraz odpowiedzialność procesów za zapis i sprzęt. Weryfikacja obejmuje kod z bieżącego katalogu roboczego i wymienione niżej testy na Windows. Tabela opisuje deklaracje i przepływ wywołań. Nie uruchamiałem okien ani nie sprawdzałem fizycznych urządzeń.

Nie byłem autorem nawigacji w `core/ui/src/host.rs`, `host/history.rs` ani wspólnego edytora w `core/ui/src/screens.rs`, `screens/canvas.rs`. Mechanizmy nawigacji, montowanie aplikacji w `hub/src/main.rs` i wspólny edytor sprawdziłem niezależnie. Po przeglądzie dodałem jedną trasę w `host.rs` i jej test w `host/history.rs`, aby przenosić identyfikator korektora sprzętowego. Rozszerzyłem też kontrolę kontraktów w `scripts/check_ui_architecture.py` i `scripts/test_ui_architecture.py`.

Podczas późniejszej aktualizacji instrukcji wykryłem brak przełącznika zgody dla starszego OLED SDK. W `screens.rs` dodałem kontrolkę do ustawień wyświetlacza, a w `screens/canvas.rs` cofnięcie zgody przy wyłączaniu ScreenNGine. Te dwa fragmenty edytora oraz powiązane zmiany w odtwarzaczu i silniku Steel są wynikiem mojej własnej poprawki po przeglądzie.

Współtworzyłem odzyskiwanie zmian i wybór urządzenia w `core/ui/src/device_panel/`, `bindings/` i `stage.rs`, komponenty audio, makr i gier w `core/ui/src/` oraz ich adaptery Steel. Przy ekranach przygotowałem pierwszą wersję importu OLED, porównanie przy zapisie, wyłączny dostęp do ekranu, powiązanie ekranów z urządzeniem oraz zmiany w adapterach Switchblade, LINK i Steel. Przy tych fragmentach raportuję przegląd własnego kodu i testy. Import oraz renderer rozszerzał inny autor.

## Wejścia i programy marek

Sprawdziłem `hub/src/registry.rs`, `hub/src/main.rs`, `launchers/src/lib.rs`, wszystkie 20 wywołań w `launchers/src/bin/` oraz funkcje montujące z poniższej tabeli. Dla nazw katalogów w pierwszej kolumnie plik wejściowy to `integrations/<katalog>/src/lib.rs`. Kolumna systemów oznacza warunki w rejestrze, bez deklaracji kompletności obsługi urządzeń.

| Katalog lub plik | Identyfikator dla `--only` | Rejestr | Panel i dodatkowe wejścia |
| --- | --- | --- | --- |
| `aim` | `aim` | Windows, Linux | `device_panel::mount` |
| `asus` | `asus` | Windows, Linux | `hardware::mount`, źródło ChatMix w Windows |
| `coolermaster` | `coolermaster` | Windows, Linux | `hardware::mount` |
| `corsair` | `corsair` | Windows | `device_panel::mount_with`, edytory peryferiów, LINK LCD |
| `dark` | `dark` | Windows, Linux | `device_panel::mount_with`, test RGB |
| `endorfy` | `endorfy` | Windows, Linux | `device_panel::mount` |
| `gainward` | `gainward` | Windows, Linux | `hardware::mount`, przełączniki |
| `genesis` | `genesis` | Windows, Linux | `device_panel::mount` |
| `gigabyte` | `gigabyte` | Windows, Linux | `hardware::mount` |
| `hyper` | `hyperngine` | Windows | `service::mount::<Hub>`, źródło ChatMix |
| `life/panel` | `lifengine` | Windows | `driving::mount`, ustawienia, makra, profile gier, ChatMix i GamePanel LCD |
| `msi` | `msi` | Windows, Linux | `hardware::mount` |
| `network` | `network` | Windows | `network::mount::<panel::Lights>` |
| `nubi` | `nubi` | Windows, Linux | `device_panel::mount` |
| `razer` | `razer` | Windows, Linux | `hardware::mount`, ChatMix i Switchblade w Windows |
| `roccat` | `roccat` | Windows | `device_panel::mount` |
| `steel/panel` | `steelngine` | Windows | `panel::mount` i `device_panel::mount_with`, ustawienia, makra, profile gier, OLED |
| `via` | `via` | Windows, Linux | `service::probe_panel` |
| `wooting` | `wooting` | Windows | `device_panel::mount` |
| `core/ui/src/extensions.rs` | `external-sdk` | Windows | `extensions::mount`, kontrolki zadeklarowane przez SDK, bez osobnego programu |
| `steel/panel` | `audiongine` | Windows, osobno | `AUDIO`, `audio_page`, `panel::sound`, profile audio |

W rejestrze Windows jest 19 integracji z katalogu `integrations/` i SDK. Linux ma 12 wpisów. AudioNGine jest osobno rejestrowane w hubie i osobno obsługiwane w `--only`. Skrót `logingine` zachowuje zgodność z `lifengine`. Program marki przekazuje argumenty do `nginehub.exe --only <id>`, a przy żądaniu zamknięcia czeka na wynik. Błąd braku programu obsługuje `core/platform/src/windows.rs`.

## Granice interfejsu

- W `core/ui/src/host.rs`, `device_panel.rs` i `macro_page.rs` wejścia integracji, edytorów i makr korzystają z `PanelView`. W `panel.rs` pola `PanelView` i `Content` oraz konstruktory przyjmujące dowolny widok lub element mają widoczność ograniczoną do pakietu. `panel::section` montuje wspólny widok kontrolera.
- `integrations/steel/panel/src/panel.rs` i `pages/` dostarczają dane i operacje silnika. Kompozycja kontrolek i obsługa interakcji korektora, miksu, mikrofonu, słuchawek, makr, gier i ustawień są w `core/ui/src/equalizer.rs`, `audio_tools/`, `game_editor.rs` i `integration_settings.rs`. Typy wspólne w `core/runtime/src/` nie wymagają zależności od Steel.
- Oprócz skryptu architektury przeszukałem 413 plików Rust i manifestów integracji pod kątem GPUI, obsługi zdarzeń, okien i dialogów Windows, innych bibliotek UI i zasobnika. Sześć trafień w trzech plikach dotyczyło importów i wywołań Win32. `life/device/src/force.rs` tworzy niewidoczne okno dla DirectInput. `life/engine/src/input.rs` uruchamia program przypisany do przycisku. `steel/panel/src/link.rs` otwiera odnośnik lub zleca Windows podniesienie uprawnień dla wskazanej operacji audio.
- Silniki Life i Steel przekazują stan zasobnika do `core/tray/src/engine.rs`. Wywołania sprawdziłem w `integrations/life/engine/src/{main,app}.rs` i `integrations/steel/engine/src/{lib,app}.rs`. Nie znalazłem w integracjach drugiego zestawu kontrolek okna ani osobnego renderera menu zasobnika.
- Kontrola statyczna dotyczy zależności pakietów i rozpoznawanych form kodu. `panel.rs` udostępnia m.in. `App`, `Context` i `Entity` przez reeksport. Sama kontrola nie izoluje kodu natywnego i nie gwarantuje wykrycia wszystkiego, co wygeneruje makro.

## Nawigacja i urządzenia

W `core/ui/src/host.rs` tryb samodzielny wywołuje wspólny `run` z jednym wpisem. Przy montażu przywracane są instancja, sekcja i rodzaj urządzenia. `host/history.rs` pamięta adresy stron, ogranicza historię do 64 pozycji i odcina przyszłą gałąź po przejściu do nowego celu. Sam host może zachować aktywny panel programu marki i widok RGB. W `driving/pages/buttons.rs` i `bindings/editor.rs` przejścia do wspólnej strony makr są warunkowane przez `in_hub`. W trybie samodzielnym Life i Steel zachowują własne wejścia do makr.

W pierwszej wersji po odłączeniu jednego z dwóch urządzeń widok wyboru mógł automatycznie otworzyć kolejne. W powtórnym przeglądzie `Request::Device` zapisywał już jawny wybór i ograniczenie do dostawcy. `Page::waiting_for()` pozwala rozwiązać jedynie pustą kategorię bez tych ograniczeń lub wybranego egzemplarza.

W `core/ui/src/sound.rs` pierwotne przejście do korektora i ponowne wyszukanie urządzenia porównywały wyłącznie ID. To samo ID może wystąpić w dwóch integracjach. Po poprawce `Request::Equaliser` przenosi dostawcę, identyfikator i rolę urządzenia w historii. `sound::resolve` wymaga jednoznacznego dopasowania, również po ponownym skanowaniu. Gdy urządzenie jest odłączone, widok pozwala poczekać albo jawnie wybrać inne. Sygnał bez ID nie uruchamia korektora sprzętowego.

W `bindings/` wybór grupy opiera się na tożsamości urządzenia. W `device_panel/recovery.rs` ponowny odczyt porównuje urządzenie, profil i dostępne wartości przed przywróceniem zmian do edytora. Nie wywołuje powtórnego zapisu sprzętu. `stage::board_layout` daje klawiaturze w RGB i przypisaniach wspólną geometrię. Brak przypisania pozycji do sygnału prowadzi do listy. Zarezerwowany klawisz Fn pozostaje nieaktywny na obsługiwanych scenach.

## Ekrany i równoległa praca

1. **Start i zakończenie.** W pierwszym przeglądzie ścieżka `--only` omijała rejestrację sterowników. Po zmianie w `hub/src/main.rs` pełny hub rejestruje na Windows cztery sterowniki, a program marki swój. `core/ui/src/host.rs` uruchamia `screens::Running` także dla marek poza trybem izolowanym. Zwolnienie obiektu wywołuje funkcje zatrzymania.
2. **Wybór fizycznego urządzenia.** `core/ui/src/devices.rs` buduje listę w `screen::discover`. `core/runtime/src/screen.rs` publikuje zakończony skan i udostępnia `display_ids`. W `integrations/razer/src/switchblade.rs` jedno urządzenie ma 11 niezależnych powierzchni. `integrations/steel/panel/src/lib.rs` wiąże klucz OLED z oryginalnym ID. Logi i Corsair korzystają z ID bezpośrednio. Widok `screens.rs` może otworzyć pojedynczy ekran lub zaproponować listę danego urządzenia bez odtwarzania identyfikatorów producenta.
3. **Przeniesienie dawnych układów.** `screens::Source` udostępnia odczyt dawnej konfiguracji. `screens::importer` sprawdza zgodność dostawcy i jednoznaczność roli. `core/runtime/src/screen/import.rs` konwertuje strony i położenia, pozostawia sterowanie wyłączone, zwraca liczbę pominiętych elementów i nie modyfikuje źródła. Import jest proponowany wyłącznie przy braku projektu. Błąd odczytu blokuje zapis.
4. **Bezpieczeństwo zapisu.** Przy odtwarzaniu szkicu Studio zachowuje podstawę porównania, informację o istnieniu pliku i status importu. `screens/canvas.rs` ponownie sprawdza ekran przy zapisie. W `screen::save_if_unchanged` porównanie aktualnie odczytanego projektu i podmiana pliku są objęte wspólną blokadą. Plik uszkodzony, usunięty, zastąpiony lub utworzony przez drugiego edytora nie zostanie cicho nadpisany przez stary szkic. Porównanie danych `Layout` pomija zmiany formatowania JSON. Nakładka SDK ma niezależny plik i wygasa po ośmiu sekundach bez aktualizacji.
5. **Wyłączność sprzętu.** `core/runtime/src/screen/workers.rs` uzyskuje nieblokującą blokadę plikową przed otwarciem wyjścia. Powierzchnie tego samego sterownika współdzielą ją do zwolnienia ostatniego uchwytu. `integrations/corsair/src/protocols/link.rs` stosuje tę samą blokadę dla bezpośredniego RGB na LCD. `integrations/life/device/src/game_panel/lcd.rs` korzysta z jednej usługi dla zegara i własnego układu. Steel uruchamia wspólny silnik przez `integrations/steel/panel/src/screens.rs` i `integrations/steel/core/src/ipc.rs`. W `core/runtime/src/ipc.rs` ten sam punkt nasłuchu może mieć jeden serwer.

### Uprawnienia starszego OLED SDK

Wcześniejsza zgoda dotyczyła roli klawiatury lub stacji. Dołączenie kolejnego egzemplarza nie daje podstaw do przeniesienia uprawnienia. Nowa zgoda `Layout.app_content` jest domyślnie wyłączona i zapisywana razem z projektem urządzenia. Panel nie zmienia pliku `steelngine.json`. W `core/runtime/src/screen/playback.rs` i `integrations/steel/engine/src/display.rs` odtwarzanie i zgłaszanie ekranów do starszego SDK korzystają z odczytu tego samego projektu i otwartej sesji. Zgoda wymaga włączonego ScreenNGine. Tymczasowa nakładka SDK sesji nie może udzielić uprawnienia. Instrukcje podano w [poradniku OLED](screen-oled.md#allow-local-apps).

## Wyniki weryfikacji

| Polecenie lub zestaw | Wynik |
| --- | --- |
| `python scripts/check_ui_architecture.py` | 36 pakietów, bez naruszeń |
| `python -m unittest discover -s scripts -p "test_ui_architecture.py"` | 9 zaliczonych |
| `cargo test --offline -p ngine-core --lib -- screen:: --skip desk::` | 38 zaliczonych |
| `cargo test --offline -p ngine-ui --lib -- device_panel:: bindings:: audio_tools:: equalizer:: host::history:: screens:: directory:: stage:: sound::` | 88 zaliczonych |
| `cargo test --offline -p steelngine -p steelngine-core -p corsair -p razer --lib` | 315 zaliczonych, 2 pominięte |
| `nginehub` na Windows, `lifengine` i `lifengine-device` | 4 testy rejestru, instalatora i tożsamości, 2 testy profili i raportów oraz 2 testy formatu LCD, wszystkie zaliczone |
| Ponowna próba po dodaniu zgody. `cargo test --offline -p ngine-core -p ngine-ui -p steelngine-engine -p steelngine --lib -- screen:: screens:: display:: --skip desk::` | 59 zaliczonych, częściowo pokrywają się z wcześniejszymi zestawami |
| `python -B -m unittest discover -s sdk/oled` | 11 zaliczonych bez sprzętu |

W zestawie integracji przeszło 17 testów SteelNGine, 114 SteelNGine Core, 102 Corsair i 82 Razer. Pominięto test fizycznej klawiatury K55 oraz wypisywanie katalogu Steel. W trakcie pracy nad importerem test szablonów zatrzymał się na pozycji „Obraz”. Po korekcie testu i ponownym uruchomieniu cały zestaw ekranów przeszedł.

Wśród testów w `core/runtime/src/screen/tests.rs` są zapis do nieistniejącego projektu, ochrona uszkodzonego pliku i równoczesna próba zastąpienia tego samego projektu. W `screen/workers.rs` sprawdziłem współdzielenie blokady przez wiele powierzchni, zwolnienie po błędzie, grupowanie identyfikatorów oraz odrzucenie drugiego procesu i przejęcie blokady po jej zwolnieniu. Ten ostatni test uruchamia kopię procesu testowego i pracuje na pliku tymczasowym.

## Ograniczenia i dalsze próby

- Blokady koordynują procesy stosujące ten sam protokół i katalog danych. Nie obejmują dowolnego oprogramowania producenta lub innego użytkownika Windows. Odczyt i zapis projektu porównują dane układu, więc identyczna treść zapisana ponownie nie tworzy konfliktu.
- Przed wydaniem warto na sprzęcie otworzyć hub i program marki równocześnie, przełączyć RGB i LCD w LINK, zamknąć proces trzymający blokadę, odłączyć urządzenie podczas zapisu i podłączyć drugi egzemplarz. Dla Switchblade warto sprawdzić każdą powierzchnię, dla Steel dwa wyświetlacze tej samej roli, a dla Logitech powrót zegara po wyłączeniu projektu.
- Na poziomie interfejsu pozostaje ręcznie ocenić przejście wstecz po wyborze jednego z dwóch urządzeń, obsługę klawiaturą i skalowanie okna w różnych DPI. Testy jednostkowe nie oceniają czytelności fizycznych wyświetlaczy ani responsywności otwartego okna.
- Po przeglądzie rozszerzyłem testy kontraktów o `macro_page::Source`, `screens::Source`, `Controller` i widoczność konstruktorów `PanelView` i `Content`. Dodatkową ochroną byłby scenariusz kompilacji odrębnej przykładowej integracji, która próbuje skonstruować surowy widok przez publiczne API.
