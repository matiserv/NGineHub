# MystNgine na Windows

MystNgine rozpoznaje sprzęt MSI i świeci nim przez [prywatną sesję OpenRGB](rgb.md). Sam nie wysyła żadnych poleceń do urządzeń.

**Nic z tej listy nie było jeszcze sprawdzone na sprzęcie.** Zakres wynika z kodu OpenRGB 1.1, a testy sprawdzają listę detektorów i rozpoznawanie bez podłączonych urządzeń.

## Co świeci

| Sprzęt | Kolory z programu | Wbudowane efekty |
| --- | --- | --- |
| Płyty główne z kontrolerem Mystic Light na USB, 109 numerów modeli | tak | tak, zapis po kliknięciu |
| Nowe płyty ze wspólnym numerem USB `0DB0:0076`, tylko znane modele | tak | zależnie od płyty, najnowsze mają same kolory |
| Karty graficzne MSI GeForce i Radeon, 123 detektory | tak | tak, zapis po kliknięciu |
| Klawiatura Vigor GK30 `0DB0:0B30` | nie | tak |
| Monitory z Mystic Light `1462:3FA4` | tak | tak |

- Vigor GK30 zapisuje każdą zmianę w swojej pamięci. Animacja z programu zużywałaby ją, więc zostają same efekty.
- Część starszych płyt przyjmuje jeden kolor na całe złącze, a nie na diodę.
- Kartę rozpoznajemy po producencie `1462` w identyfikatorze PCI. Karta, której OpenRGB nie zna, zostaje tylko nazwą na liście.
- Monitory są wśród akcesoriów świetlnych, bo hub nie ma dla nich kategorii.
- Pomp i wentylatorów program nie rusza. Tryb „Fan control” nie trafia na listę efektów.

Długość taśm na złączach `JRAINBOW`, `JCORSAIR`, `JAF` i `JARGB` hub przenosi z ustawień OpenRGB użytkownika, tak samo jak na płytach GIGABYTE. Bez nich złącze ma zero diod i pozostaje ciemne.

## Bezpieczeństwo płyt głównych

Starsze wersje OpenRGB potrafiły trwale uszkodzić kontroler światła na płytach MSI. Autorzy piszą w kodzie, że błąd usunęli, ale niesprawdzone modele zostawili wyłączone. Trzymamy się tego podziału i dokładamy własne ograniczenia.

- Do kontrolera płyty pisze wyłącznie OpenRGB. MystNgine nie ma własnego kodu HID.
- Detektory płyt działają tylko wtedy, gdy Windows podaje MSI jako producenta płyty. Sama karta MSI ich nie uruchamia.
- Numer `0DB0:0076` ma wiele różnych płyt. OpenRGB wysyła do nich pusty raport `0x51`, zanim sprawdzi nazwę. Dlatego włączamy te dwa detektory tylko dla 35 nazw i 7 numerów modeli, które OpenRGB opisuje. Inny wariant płyty o tym samym numerze pozostaje tylko rozpoznany.
- Kolory z programu używają trybu bez zapisu do pamięci flash. Zapis następuje tylko po kliknięciu.

Pozostaje jedno znane ryzyko. Jeśli starsza płyta z listy nie odpowie na odczyt ustawień, na przykład gdy zajmuje ją MSI Center, OpenRGB wyśle jej ten sam pusty raport. Nie znaleźliśmy opisu, co wtedy robi kontroler. Najbezpieczniej zamknąć MSI Center przed użyciem świateł.

Płyta MPG X570 GAMING PRO CARBON WIFI (`7B93`) ma w OpenRGB włączony detektor, choć jedno zgłoszenie opisuje, że po efekcie „Double Meteor” jej kontroler zniknął z USB. Zgłoszenie nie ustala przyczyny.

## Czego nie włączamy

| Detektor OpenRGB 1.1 | Powód |
| --- | --- |
| Płyty `3EA4`, `4459`, `7B10`, `7B94`, `7B96`, `7C42`, `7C70`, `7C85`, `7C88`, `7C89`, `7C96`, `7C99`, `905D` | OpenRGB sam ich nie włącza z powodu ryzyka uszkodzenia |
| MSI-RGB | pisze do układu SuperIO na każdej płycie MSI jeszcze przed sprawdzeniem modelu, a ten układ steruje też wentylatorami |
| MSI Optix controller | widzi ten sam monitor co drugi detektor, więc jeden ekran miałby dwa kontrolery |
| Laptopy: MSI Laptop, GE68HX, 3-Zone, `1562`, `1563`, `1564`, `1565` | wbudowanej klawiatury nie da się odłączyć, gdy przestanie odpowiadać |

Sterownik MSI-RGB pomijamy także w dołączonym OpenRGB użytkownika.

## Tylko rozpoznawane

- Płyty MSI bez kontrolera USB z listy, w tym z samym układem SuperIO.
- Karty, których nie zna OpenRGB 1.1.

## Czego nie ma

Myszy Clutch, słuchawek Immerse i pozostałych klawiatur Vigor program nie wykrywa. OpenRGB 1.1 nie ma dla nich detektorów, a my nie znaleźliśmy publicznego opisu DPI, odpytywania ani baterii. Numerów USB nie zgadujemy.

## Źródła

Z tych projektów pochodzą fakty. Kodu nie kopiowaliśmy.

- [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers), GPL-2.0. Katalogi MSIMotherboardController, MSIGPUController, MSIMonitorController, MSIOptixController, MSIVigorController i MSIRGBController. Ostrzeżenie o uszkodzeniach i lista wyłączonych płyt są w `MSIMotherboardControllerDetect.cpp`.
- [Zgłoszenie 389 w OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/issues/389), płyta `7B93`.
- [Opis sterownika msi_mystic_light w jądrze Linuksa](https://docs.kernel.org/next/hwmon/msi_mystic_light.html). Niezależnie potwierdza numery `1462:7C94`, `1462:7D75`, `1462:7D76` i to, że `0DB0:0076` trzeba rozróżniać po nazwie płyty.

Testy uruchomisz poleceniami `cargo test --locked -p msi --lib` i `cargo test --locked -p ngine-core --lib openrgb`.
