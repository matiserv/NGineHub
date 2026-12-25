# RazeNGine na Windows

W NGineHub wybierz sprzęt w **Rozpoznanych urządzeniach** lub uruchom samodzielny panel `razer.exe`. Lista korzysta ze wspólnego skanu USB. Rozpoznanie urządzenia nie wymaga uruchomienia OpenRGB ani Synapse. W przypadku sprzętu bezprzewodowego system może widzieć sam odbiornik także po wyłączeniu urządzenia.

Przed włączeniem podświetlenia zamknij Synapse. Do sterowania służy [prywatna sesja OpenRGB 1.1](rgb.md). Klient odrzuca kontrolery bez diod i sprawdza tryb sterowania kolorem poszczególnych diod. Aby dołączyć sprzęt do wspólnego efektu, pokaż go na mapie 2D i zapisz układ. Przy dwóch jednakowych myszach ustaw pozycję każdego egzemplarza oddzielnie.

[Ustawienia sprzętowe](razer-settings.md) ma 220 identyfikatorów. W pamięci urządzenia zostają czułość, poziomy DPI, efekt i jasność podświetlenia, [przypisania przycisków](razer-settings.md#dodatkowe-przyciski-myszy), ustawienia rolki, uśpienie i próg baterii. Zwykłe odpytywanie do 1000 Hz może wrócić do poprzedniej wartości po odłączeniu, bo źródła nie potwierdzają jego trwałości. [Basilisk V3 Pro](razer-settings.md#pamięć-myszy-basilisk-v3-pro) pozwala też przełączać zapisane profile. Efekty wspólnego RGB działają tylko przy włączonym programie. Firmware nie aktualizujemy.

[Profile, przyciski i makra](razer-profiles.md) są dostępne dla wszystkich 131 identyfikatorów myszy i 141 identyfikatorów klawiatur z katalogu. Edytor korzysta z wejść rozpoznawanych przez Windows i działa także bez uruchamiania OpenRGB. Wybierz **Dodaj akcję**, gdy chcesz rozróżnić dwa egzemplarze tego samego modelu.

## Zakres rozpoznawania

[Katalog USB](../integrations/razer/src/catalog.rs) obejmuje 342 identyfikatory produktu firmy Razer (`VID 1532`). Osobne numery wersji przewodowych i bezprzewodowych liczymy oddzielnie. Liczby w tabeli opisują zakres katalogu. Reakcja sprzętu wymaga sprawdzenia na poszczególnych urządzeniach.

| Kategoria w hubie | Rozpoznawane PID | Z detektorem OpenRGB 1.1 | Z ustawieniami w urządzeniu |
| --- | ---: | ---: | ---: |
| Klawiatury, bloki klawiszy i klawiatury laptopów | 141 | 91 | 72 |
| Myszy i ich odbiorniki | 131 | 60 | 122 |
| Podkładki | 8 | 8 | 7 |
| Słuchawki | 32 | 16 | 1 |
| Mikrofony | 2 | 1 | 0 |
| Głośniki i soundbary | 5 | 4 | 2 |
| Paski LED, stacje, stojaki i obudowy | 23 | 15 | 16 |
| Razem | 342 | 195 | 220 |

Stacje dokujące, stojaki, podstawki, ładowarki, obudowy i monitory Raptor nie mają w hubie własnej kategorii. Pokazujemy je razem z paskami LED.

Numery produktów sprawdzono w [wykazie OpenRazer](https://openrazer.github.io/#devices) i [tabeli identyfikatorów OpenRGB 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerDevices.h). Wpisy `usb` zapewniają samą identyfikację. Wpisy `rgb` mają również [zarejestrowany detektor OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerControllerDetect.cpp). Faktyczna obsługa animacji zależy od trybu kontrolera, wersji firmware i połączenia. OpenRazer służy jako źródło danych identyfikacyjnych, bez instalowania jego sterowników.

### Nowe identyfikatory

- Z OpenRazer: 003F, 005F, 007E, 0095, 00A4, 00B3, 00DA, 00DB, 00DE, 00DF, 00E0, 00E5, 00E6, 00F1, 0215, 02CD, 02E0, 02E1, 02E3, 02EA, 0F07, 0F08, 0F0D, 0F12, 0F13, 0F17, 0F1A, 0F1D, 0F20, 0F26, 0F28, 0F2B.
- Z [tabeli OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/master/Controllers/RazerController/RazerDevices.h): 00E2, 00E3, 0F35, 0F52.
- Z [propozycji zmian w OpenRazer](https://github.com/openrazer/openrazer/pulls): 0033, 0075, 023E, 0277, 027B, 02B1, 02B7, 02C2, 02C4, 02C9, 02CC, 02D0, 02EB, 051A–051D, 052C, 053C, 0555, 055C, 0565, 056E, 056F, 0576, 0577, 0579, 057A, 057C, 057D, 0904, 0F43, 0F53. Te modele tylko rozpoznajemy.
- Z propozycji zmian i [pomiarów OpenSnek](https://github.com/gh123man/OpenSnek): 00EA i 00EB, razem z ustawieniami.

Pomijamy numery Bluetooth z producentem `068E`, `0F57`, czyli dźwięk w stacji Thunderbolt 5 rozpoznanej już jako `0F53`, oraz `0F21` opisany niżej.

## Wybór egzemplarza

[Moduł identyfikacji](../integrations/razer/src/detect.rs) sprawdza producenta, [typ urządzenia SDK](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/RGBController/RGBControllerInterface.h) oraz [nazwę kontrolera lub jego wariantu](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerDevices.cpp). Gdy OpenRGB podaje ścieżkę HID, hub weryfikuje VID i PID oraz ustala fizycznego rodzica USB przez [API huba](../core/runtime/src/adapters.rs). Po odłączeniu nie wybiera zastępczej myszy. Bez ścieżki wymagany jest dokładnie jeden podłączony egzemplarz odpowiadający nazwie i dostępnym identyfikatorom.

Niektóre urządzenia współdzielą numery. OpenRGB 1.1 przypisuje `1532:0F21` zarówno słuchawkom Kraken Kitty Black Edition, jak i stacji Thunderbolt 4 Dock Chroma. Tę parę pomijamy. Kraken Kitty Black Edition V2 (`1532:0560`) ma oddzielny wpis. Akcesoria, nieznane numery oraz dodatkowe kontrolery współdzielące ścieżkę odbiornika o innym PID nie dostają poleceń na podstawie samej marki.

## Paski LED i złącza ARGB

| Model | PID | Złącza w OpenRGB 1.1 |
| --- | --- | --- |
| Chroma HDK | `0F09` | 4 × 16 LED |
| Chroma PC Case Lighting Kit | `0F0E` | 2 × 16 LED |
| Chroma Addressable RGB Controller | `0F1F` | 6 złączy o regulowanej długości |

HDK i zestaw do obudowy mają [stały układ stref](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerDevices.cpp). [HDK obsługuje cztery paski](https://www.razer.com/newsroom/product-news/razer-takes-chroma-lighting-beyond-peripherals-with-the-hardware-development-kit), więc OpenRGB może wyświetlać również niewykorzystane złącza.

Dla [Chroma Addressable RGB Controller](https://dl.razerzone.com/master-guides/RazerSynapse3/CHROMAADDRESSABLERGBCONTROLLER-00003870-en.pdf#page=7) zacznij w **Rozpoznanych urządzeniach**. Wybierz kontroler i ustaw liczbę diod dla każdego złącza zgodnie z numeracją na obudowie. Nieużywane złącza pozostaw na 0. Hub dopuszcza do 80 diod na złącze i łącznie do 240 na kontroler. Kliknij **Zapisz liczbę diod**, a następnie sprawdź kolory w **Podświetleniu**. Na mapie 2D cały kontroler zajmuje jeden element. Efekt przechodzi przez używane złącza w kolejności ich numerów.

[Sterownik OpenRGB 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerController/RGBController_RazerAddressable.cpp) zaczyna od sześciu pustych stref. Hub przechowuje ich długości w `%LOCALAPPDATA%\NGineHub\razer-strips\<identyfikator USB>.json`. [Przy ponownym skanowaniu](../core/runtime/src/openrgb/razer_strip.rs) sprawdza model, ścieżkę HID i rodzica USB. W prywatnej sesji wysyła [ResizeZone](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/NetworkServer.cpp) wyłącznie dla zmienionych złączy. Każdą zmianę potwierdza ponownym odczytem wszystkich sześciu stref. Urządzenie bez numeru seryjnego może po zmianie portu USB wymagać ponownego ustawienia długości.

Podłączaj **jeden kontroler 0F1F** na sesję. [Detektor OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerControllerDetect.cpp) dobiera dwa interfejsy według modelu. Przy kilku takich samych kontrolerach oba interfejsy mogą pochodzić z różnych egzemplarzy. W takiej sytuacji hub wstrzymuje sterowanie tym modelem. Po odłączeniu dodatkowego egzemplarza uruchom ponownie sesję OpenRGB.

## Weryfikacja

`cargo test --locked -p ngine-core --lib openrgb` obejmuje m.in. początkowo puste złącza, granice długości, zmianę kolejności złączy przy tej samej sumie LED, zapis i reset ustawień oraz obsługę pakietu SDK przez lokalny serwer testowy. Testy nie wysyłają poleceń do sprzętu.

`cargo test --locked -p razer --lib` sprawdza kolejność i unikalność PID, zgodność z lokalną listą detektorów, przypisanie do mapy, brak dopasowania dla obcej marki, dwie identyczne myszy oraz odłączenie podczas skanowania. Testy używają przykładowych opisów USB i HID. Reakcja fizycznych diod wymaga osobnego sprawdzenia na danym urządzeniu.
