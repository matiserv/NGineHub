# RazeNGine na Windows

W NGineHub wybierz sprzęt w **Rozpoznanych urządzeniach** lub uruchom samodzielny panel `razer.exe`. Lista korzysta ze wspólnego skanu USB. Rozpoznanie urządzenia nie wymaga uruchomienia OpenRGB ani Synapse. W przypadku sprzętu bezprzewodowego system może widzieć sam odbiornik także po wyłączeniu urządzenia.

Przed włączeniem podświetlenia zamknij Synapse. Do sterowania służy [prywatna sesja OpenRGB 1.1](rgb.md). Klient odrzuca kontrolery bez diod i sprawdza tryb sterowania kolorem poszczególnych diod. Aby dołączyć sprzęt do wspólnego efektu, pokaż go na mapie 2D i zapisz układ. Przy dwóch jednakowych myszach ustaw pozycję każdego egzemplarza oddzielnie. Panel nie zmienia DPI, przypisań przycisków ani firmware.

## Zakres rozpoznawania

[Katalog USB](../integrations/razer/src/catalog.rs) obejmuje 268 identyfikatorów produktu firmy Razer (`VID 1532`). Osobne numery wersji przewodowych i bezprzewodowych liczymy oddzielnie. Tabela podaje liczbę identyfikatorów, a nie liczbę przetestowanych urządzeń.

| Kategoria w hubie | Rozpoznawane PID | W tym z detektorem OpenRGB 1.1 |
| --- | ---: | ---: |
| Klawiatury, bloki klawiszy i klawiatury laptopów | 124 | 91 |
| Myszy | 114 | 60 |
| Podkładki | 8 | 8 |
| Słuchawki | 17 | 16 |
| Mikrofony | 1 | 1 |
| Głośniki i soundbary | 4 | 4 |
| Razem | 268 | 180 |

Numery produktów sprawdzono w [wykazie OpenRazer](https://openrazer.github.io/#devices) i [tabeli identyfikatorów OpenRGB 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerDevices.h). Wpisy `usb` zapewniają samą identyfikację. Wpisy `rgb` mają również [zarejestrowany detektor OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerControllerDetect.cpp). Faktyczna obsługa animacji zależy od trybu kontrolera, wersji firmware i połączenia. OpenRazer służy jako źródło danych identyfikacyjnych, bez instalowania jego sterowników.

## Wybór egzemplarza

[Moduł identyfikacji](../integrations/razer/src/detect.rs) sprawdza producenta, [typ urządzenia SDK](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/RGBController/RGBControllerInterface.h) oraz [nazwę kontrolera lub jego wariantu](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerDevices.cpp). Gdy OpenRGB podaje ścieżkę HID, hub weryfikuje VID i PID oraz ustala fizycznego rodzica USB przez [API huba](../core/runtime/src/adapters.rs). Po odłączeniu nie wybiera zastępczej myszy. Bez ścieżki wymagany jest dokładnie jeden podłączony egzemplarz odpowiadający nazwie i dostępnym identyfikatorom.

Niektóre urządzenia współdzielą numery. OpenRGB 1.1 przypisuje `1532:0F21` zarówno słuchawkom Kraken Kitty Black Edition, jak i stacji Thunderbolt 4 Dock Chroma. Tę parę pomijamy. Kraken Kitty Black Edition V2 (`1532:0560`) ma oddzielny wpis. Akcesoria, nieznane numery oraz dodatkowe kontrolery współdzielące ścieżkę odbiornika o innym PID nie dostają poleceń na podstawie samej marki.

## Weryfikacja

`cargo test --locked -p razer --lib` sprawdza kolejność i unikalność PID, zgodność z lokalną listą detektorów, przypisanie do mapy, brak dopasowania dla obcej marki, dwie identyczne myszy oraz odłączenie podczas skanowania. Testy używają przykładowych opisów USB i HID. Reakcja fizycznych diod wymaga osobnego sprawdzenia na danym urządzeniu.
