# EndoNgine na Windows

EndoNgine rozmawia z klawiaturami i myszami Endorfy, dawniej SPC Gear, bez programów producenta. Ustawienia trafiają do pamięci urządzenia. Pełna lista z numerami USB jest w [katalogu](../integrations/endorfy/src/catalog.rs), protokół klawiatur w [evision.rs](../integrations/endorfy/src/evision.rs), a myszy we wspólnym [compx.rs](../core/runtime/src/protocols/compx.rs).

**Nic z tej listy nie było jeszcze sprawdzone na naszym sprzęcie.** Bajty pochodzą z opisów poniżej, a testy sprawdzają je na urządzeniach udawanych w pamięci.

## Co można ustawić

| Urządzenia | Ustawienia | Kolory z programu |
| --- | --- | --- |
| Omnis `3299:0012`, GK650K `3299:4E93` | podświetlenie | tak |
| GK630K `3299:4E5B` | podświetlenie | nie |
| Klawiatura TKL `3299:0054` | podświetlenie, odpytywanie, blokada klawisza Windows | nie |
| Thock V2 75% na kablu `3738:00CA` | jak wyżej | tak |
| Thock V2 bezprzewodowe: 75%, TKL, pełna, Compact, Celeris 1800 | jak wyżej i bateria, kablem oraz przez odbiornik | nie |
| LIV Plus Wireless `3299:00A7` | poziomy DPI, odpytywanie do 1000 Hz, debounce, bateria | nie |

## Tylko bateria

LIV Plus Wireless `3299:00A6` i `3738:00AE`, LIV Wireless `3738:00B0`–`00B2` oraz LIX Plus Wireless `3299:006A`, `006C`, `006E`, `0074`, `5406`. To elektronika Compx, ale układu pamięci tych myszy nikt nie sprawdził. Numery `006E` i `0074` źródła opisują tylko jako mysz Endorfy, więc tak też nazywa ją panel.

## Klawiatury EVision

Polecenie to raport `04` o długości 64 bajtów na interfejsie 1, strona `FF1C`, funkcja `92`: `04 suma(2) polecenie długość adres(2) 00 dane(56)`. Suma obejmuje bajty od czwartego. Klawiatura powtarza w odpowiedzi polecenie i adres, a ósmy bajt różny od zera oznacza odmowę.

| Polecenie | Znaczenie |
| --- | --- |
| `01`, `02` | otwarcie i zamknięcie pamięci |
| `05`, `06` | odczyt i zapis ustawień |
| `12`, `13` | kolory na żywo i ich koniec, bez zapisu w pamięci |
| `1A` | bateria: procent i znak ładowania |

Pod adresem `0` jest numer profilu, a trzy profile zaczynają się od `1` co `40`. Program zmienia tylko bieżący.

| Bajt profilu | Zawartość |
| --- | --- |
| `00`–`04` | efekt, jasność 0–4, tempo od 0 (najszybsze), kierunek, własne barwy |
| `05`–`07` | kolor |
| `14` | blokada klawisza Windows |
| `15` | odpytywanie: w Thock V2 `0`–`3` to 125–1000 Hz, a w `3299:0054` odwrotnie |

W pozostałych klawiaturach znaczenia bajtów `14` i `15` nikt nie potwierdził, więc panel ich nie pokazuje. Nieznane bajty wracają bez zmian.

Program nie ma poleceń przywracania ustawień, zapisu makr, zapisu kolorów klawiszy ani aktualizacji. Pilnuje tego test.

## Kolory z programu

Klatka zajmuje osiem raportów `12` i trafia tylko do pamięci ulotnej. Po chwili ciszy klawiatura sama wraca do zapisanego efektu, dlatego program powtarza ostatnią klatkę co 200 ms. Wraca do niego także po poleceniu `13` i po przerwaniu programu.

Numery diod znamy dla Omnis i GK650K oraz dla Thock V2 75% na kablu. Wtyczka do GK630K przełącza klawiaturę zapisem w pamięci i używa innego polecenia, więc tam kolorów z programu nie ma.

OpenRGB obsługuje Omnis, a jego odmiana także GK650K. Nie włączaj w nim tych samych klawiatur, gdy steruje nimi NGineHub.

## Tylko rozpoznawane

| Model | Powód |
| --- | --- |
| Omnis `3299:0026`, `002D`, Thock TKL `0041`, `0070`, GK650K Omnis `4E9C`, GK630K `4E5A` | znany jest numer USB, ale nikt nie potwierdził protokołu |
| Thock V2 `3738:00CB` | zgłoszenie podaje inny układ, Sonix |
| LIV na kablu `3738:00B3`, `00B4` | ustawień nie da się odczytać, a każdy zapis nadpisuje przyciski |
| VIRO Wireless `3738:0072`, `00EE`, `00F0` | źródła podają dwa różne pytania o baterię i żadnego nie sprawdzono na słuchawkach |
| VIRO Infra `3738:00A9` | polecenia programu producenta są nieznane |

## Czego nie wiadomo

- Numerów USB przewodowych LIX, GEM, GEM Plus, LYRA oraz klawiatur GK530, GK540 i EK. Nie zgadujemy ich, więc program tych modeli nie rozpozna.
- Czy GK630K ma dokładnie ten sam układ ustawień co Omnis. Opisuje go jedno źródło, które zapisuje tylko rodzaj efektu.
- Jaki model kryje się pod `3299:0054`. Autor sterownika podaje tylko układ TKL.
- Klawiatura Thock 75% Wireless zgłaszana jako `05AC:024F`. To numer Apple używany przez wiele tanich klawiatur, więc go nie przejmujemy.
- Czy zmiana odpytywania odłącza klawiaturę na chwilę. Jeśli tak, panel może pokazać błąd, choć zapis się udał.
- Efekt „Wzgórza” bierze jedną z czterech barw z osobnego bajtu. Panel jej nie zmienia.

## Źródła

Z tych projektów pochodzą fakty o protokołach. Kodu nie kopiowaliśmy.

- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), sterownik EVision V2, oraz zgłoszenia nowych urządzeń.
- [OpenRGB-SPC-Gear-GK650K](https://github.com/KRtekTM/OpenRGB-SPC-Gear-GK650K): GK650K w układzie Omnis.
- [ENDORFY-macOS](https://github.com/qMvhmoud/ENDORFY-macOS): Thock V2, odczyt sprawdzony na klawiaturze.
- [endorfy-driver](https://github.com/hypeedev/endorfy-driver): `3299:0054`.
- [EndorfyV2SignalRGB](https://github.com/VakoZiom/EndorfyV2SignalRGB): numery diod Thock V2 75%.
- [signalrgb-spc-gear](https://github.com/cocoKoniQ/signalrgb-spc-gear): GK630K.
- [openmouse-liv-plus-wireless-support](https://github.com/mikilimj/openmouse-liv-plus-wireless-support): LIV Plus Wireless, sprawdzone na myszy.
- [Endorfy-LIV-Onyx-White-Linux](https://github.com/DanFormerly/Endorfy-LIV-Onyx-White-Linux): LIV na kablu.
- [battery-hub](https://github.com/battery-hub/battery-hub) i [Wireless-Device-Battery-Monitor](https://github.com/ferloom/Wireless-Device-Battery-Monitor): bateria i numery USB.

Testy uruchomisz poleceniem `cargo test --locked -p endorfy --lib`.
