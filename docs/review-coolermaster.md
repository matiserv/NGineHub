# CoolNgine na Windows

CoolNgine rozpoznaje sprzęt Cooler Master po numerze USB i świeci nim przez [prywatną sesję OpenRGB](rgb.md). Sam nie wysyła żadnych poleceń do urządzeń.

**Nic z tej listy nie było jeszcze sprawdzone na sprzęcie.** Zakres wynika z kodu OpenRGB 1.1, a testy nie wymagają podłączonych urządzeń.

## Co świeci

| Sprzęt | Kolory z programu | Wbudowane efekty |
| --- | --- | --- |
| Klawiatury MasterKeys Pro L, Pro L White i Pro S, CK530, CK530 V2, CK550, CK550 V2, CK552, MK730, MK750, SK622, SK630, SK650, SK652, SK653 | tak | tak |
| Myszy MM530, MM711, MM712, MM720, MM730 | tak | tak |
| Podkładki MP750 Medium, Large i XL | nie | tak |
| ARGB LED Controller `1011` i Small ARGB `1000` | tak, zależnie od oprogramowania | tak |
| RGB LED Controller `004F` | nie | tak |
| ARGB Gen 2 A1, A1 V2 i A1 Mini | tak | tak |
| Karty AMD Radeon RX 6000 i RX 6900 z kontrolerem Cooler Master | tak | tak |
| Monitory GM27-FQS i GM34-CWQ, biurko GD160 | nie | tak |

- Kolory z programu wymagają trybu „Direct”, czyli przesyłania klatek bez zapisu. Podkładki, kontroler RGB i starsze oprogramowanie kontrolerów ARGB go nie mają. Zwykłe polecenie efektu może zapisywać się w pamięci, więc nie używamy go do animacji.
- Monitory i biurko same zapisują każdą zmianę, więc mają tylko efekty.
- Tryby oddające złącze płycie głównej nie trafiają na listę efektów.
- Monitory, biurko i kontrolery są wśród akcesoriów świetlnych, bo hub nie ma dla nich osobnych kategorii.
- Pomp i wentylatorów program nie rusza. Zmienia tylko światło podłączone do kontrolera.

## Długość taśm

Złącza kontrolerów `1011` i `1000` startują z zerem diod. Hub przenosi długości z ustawień OpenRGB użytkownika, jeśli zgadza się model, port USB i nazwa złącza. Robi to tylko w prywatnej sesji i tylko dla pustych złączy. Kontroler Small ARGB bez zapisanej długości nie ma żadnej diody, więc nie pojawi się w podświetleniu. W kontrolerze `1011` świeci wtedy samo złącze 12 V.

Kontrolery A1 same podają długość, więc hub ich nie zmienia. W dołączonym OpenRGB użytkownika nie zmienia żadnych długości.

## Tylko rozpoznawane

| Model | Powód |
| --- | --- |
| MK850, SK620 Black i White | OpenRGB 1.1 ma dla nich detektor, ale nie tworzy z niego kontrolera |
| CK351, CK570 V2, CK720, CK721, CK721 Line, MK721, MK770, SK631, SK651 | OpenRGB zna tylko numer USB |
| MM531 | detektor jest w OpenRGB wyłączony |

## Czego nie ma

- DPI, odpytywania, baterii i przypisań przycisków. Opis protokołu MM712 w OpenRGB obejmuje światło, zmianę profilu i zapis, a dla pozostałych myszy nie znaleźliśmy żadnego opisu.
- Chłodzenia AMD Wraith Prism. Ma numer producenta Cooler Master, ale jest osobnym urządzeniem i jego detektor pozostaje wyłączony.
- Słuchawek i chłodzeń wodnych. Nie mamy dla nich potwierdzonych numerów USB.

## Czego nie wiadomo

- Czy złącze 12 V kontrolera `1011` zapamiętuje kolor. OpenRGB steruje nim w trybie „Direct” poleceniem zwykłego efektu, a nie oznacza tego trybu jako zapisującego. Pozostałe cztery złącza dostają kolory osobnym poleceniem.

## Źródła

Z tych projektów pochodzą fakty. Kodu nie kopiowaliśmy.

- [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/CoolerMasterController), GPL-2.0. Numery USB, tryby, nazwy złączy i opis protokołu MM712.
- `CMKeyboardDevices.h` z tego samego katalogu podaje pochodzenie numerów klawiatur: [libcmmk](https://github.com/chmod222/libcmmk), [ck550-macos](https://github.com/vookimedlo/ck550-macos) i [wtyczki SignalRGB](https://gitlab.com/signalrgb/signal-plugins).

Testy uruchomisz poleceniem `cargo test --locked -p coolermaster --lib`.
