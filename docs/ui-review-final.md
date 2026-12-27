# Niezależny przegląd wspólnego interfejsu

Przegląd statyczny z 27 grudnia 2026 r. obejmuje drzewo robocze podczas migracji. Ustalenia poniżej dotyczą momentu kontroli. Późniejsze poprawki wymagają ponownego sprawdzenia.

> **Aktualizacja po przeglądzie.** Powtórna kontrola potwierdziła migrację rysowania do `core/runtime/src/screen/fallback.rs`, dialogu do wspólnego panelu mikrofonu i otwierania adresów do warstwy platformy. Ścieżka `Feeds::shared_stats` zachowuje dostęp do samej temperatury. Dodatkowe ustalenia dotyczące VRAM i skali temperatur oraz wyniki testów po poprawkach opisuje [raport wdrożeniowy](ui-ux-review.md).

## Granice modułów

Porównałem wpisy w `hub/src/registry.rs` z punktami wejścia wszystkich 19 integracji oraz przeszukałem ich źródła i manifesty pod kątem bibliotek UI, rysowania, obsługi okien, dialogów i menu.

| Wejście do wspólnego interfejsu | Integracje |
| --- | --- |
| `device_panel` | aim, corsair, dark, endorfy, genesis, nubi, roccat, wooting |
| `hardware` | asus, coolermaster, gainward, gigabyte, msi, razer |
| `service` | hyper, via |
| `driving`, `network`, `panel` i `device_panel` | life, network, steel |

Hub rejestruje dostawców, a programy marek przekazują `--only` do tego samego hosta. AudioNGine i rozszerzenia SDK również używają wspólnych widoków. W `core/ui/src/panel.rs` konstruktory przyjmujące dowolny widok lub element mają zasięg pakietu. Wybór zakładek i komponentów w Steel mieści się w umowie. Okno DirectInput w Life jest niewidoczne i służy urządzeniu. Nie znalazłem osobnego drzewa GPUI ani własnego menu zasobnika w integracjach.

## Miejsca zgłoszone podczas przeglądu

1. W `integrations/corsair/src/protocols/link/lcd.rs` funkcje `render` i `clock` składały obraz i rysowały cyfry. W `integrations/life/device/src/game_panel/lcd.rs` funkcja `frame(Some(...))` rysowała drugi zegar po wyłączeniu projektu. Oba tryby wymagają wspólnego renderowania w core. Kodowanie JPEG, układ bitów i transmisja HID należą do sterowników.
2. W `integrations/steel/panel/src/panel.rs` funkcja `choose_path` sama konfigurowała dialog wyboru folderu. Ponowny odczyt potwierdził przeniesienie dialogu do `core/ui/src/audio_tools/mic.rs`. W `integrations/steel/panel/src/link.rs` funkcja `launch` bezpośrednio wywoływała `ShellExecuteW`. Mechanizm otwierania adresu i uruchamiania operacji systemowych należy do warstwy platformy.

## Dashboard i ScreenNGine

Karty GPUI w `core/ui/src/home/dashboard` i renderer pikseli w `core/runtime/src/screen/paint` używają wspólnych `Metric`, `Snapshot`, `Reading` i `History`. Żądania trafiają do `telemetry::Snapshot::read`. Moduł `telemetry/shared.rs` koordynuje producentów między procesami, z lokalnym odczytem w razie niedostępności pamięci współdzielonej. `core/oled` udostępnia renderer z runtime.

Ograniczenie zgodności dotyczy niepełnych pomiarów GPU. Adapter `legacy` w `integrations/steel/engine/src/system.rs` wymaga obciążenia, pamięci i temperatury razem. `Snapshot::current` odtwarza te pola z danych silnika. Gdy dostępna jest tylko temperatura, Dashboard może ją pokazać, a ekran korzystający z tego adaptera zgłosi brak odczytu. Warto sprawdzić ten przypadek osobnym testem obu ścieżek.

## Zakres weryfikacji

Skrypt `scripts/check_ui_architecture.py` zgłosił 36 pakietów bez naruszeń, a wszystkie 9 testów `test_ui_architecture.py` przeszło. Kontrola wzorców nie rozpoznawała lokalnego rysowania cyfr i wywołania dialogu przez reeksport kontekstu. Ten przegląd nie obejmował kompilacji, oceny okien, tłumaczeń ani prób sprzętowych.
