# SteelNgine

Integracja NGineHub dla słuchawek, myszy, klawiatur i podkładek SteelSeries.
Mikrofon może być dowolny. W hubie wybierz **SteelNgine**.

Do uruchomienia integracji osobno służą te same pliki wydania Windows.

- `steelngine.exe` otwiera okno z ustawieniami i włącza silnik.
- `steelngine-engine.exe` pracuje w tle i ma ikonę w zasobniku. Obsługuje pokrętło, mikrofon,
  światła, ekrany i makra, także po zamknięciu okna.
- `steelngine_effect.dll` zawiera dwa nieobowiązkowe efekty Windows — osobne
  korektory Gry i Czatu oraz czysty głos w mikrofonie.

Ustawienia obu trybów leżą obok programu w `steelngine.json`. Starszy plik
`ustawienia.json` jest odczytywany przy migracji, jeśli zawiera sekcje
`channels` i `mic` właściwe dla SteelNgine.

## Pierwsze kroki

1. Zamknij SteelSeries GG i wyłącz jego autostart. Oba programy sterują tymi samymi
   urządzeniami.
2. W Discordzie wybierz słuchawki jako wyjście. Urządzenia Sonara zniknęły razem z GG.
3. Zakładka **Miks**: kręć pokrętłem na słuchawkach. Przy każdym programie wybierasz Grę albo
   Czat i jego własną głośność.
4. Zakładka **Program**: „Osobne korektory bez opóźnienia” włącza osobny kształt dla Gry i Czatu.
5. Zakładka **Mikrofon**: „Czysty głos prosto w mikrofonie” sprawia, że Discord i każdy inny
   program słyszy oczyszczony głos z Twojego zwykłego mikrofonu. W Discordzie wyłącz Krisp.
   Możesz też użyć wirtualnego kabla, o czym niżej.

## Drogi dźwięku i opóźnienie

| | Prosto w słuchawki | Prosto, z efektem w Windows | Przez wirtualny kabel |
|---|---|---|---|
| Dodane opóźnienie | 0 ms | 0 ms | około 29 ms (zmierzone) |
| ChatMix | tak | tak | tak |
| Korektor | w słuchawkach, wspólny | osobny dla Gry i Czatu | osobny dla Gry i Czatu |
| Oczyszczanie głosu rozmówców | nie | nie | tak |
| Wymaga | niczego | zgody administratora | sterownika kabla |

Domyślna jest pierwsza. Gra i Czat wybierają drogę niezależnie od siebie. Bufory samego kabla nie
wydłużają drogi Gry i Czatu, bo silnik zbiera dźwięk już na jego wejściu.

### Efekt w Windows

Windows wczytuje `steelngine_effect.dll` do własnego silnika dźwięku i woła go osobno dla
każdego strumienia, zanim je zmiesza. Efekt nie ma żadnego bufora, więc nie dodaje opóźnienia.

- Efekt nie wie, z którego programu jest strumień. Silnik rozpoznaje to po poziomach: miernik
  programu w Windows pokazuje dokładnie, co do bitu, szczyt jednej z ostatnich porcji jego
  strumienia. Wystarczą trzy trafienia, a do tego czasu strumień gra bez korektora.
- Efekty Microsoftu, które już są w słuchawkach, działają dalej wewnątrz naszego.
- Gdy silnik nie działa, dźwięk przechodzi bez zmian.
- Włączenie kopiuje bibliotekę do `Program Files\SteelNgine`, zakłada plik wymiany w
  `ProgramData\SteelNgine`, zmienia jeden wpis efektów słuchawek i na kilka sekund zatrzymuje
  usługę dźwięku. Wyłączenie cofa to wszystko.
- Windows może odmówić wczytania biblioteki. Program pozostawia ochronę AudioDG włączoną.
  Możesz wtedy korzystać z bezpośredniego wyjścia albo osobno zainstalowanego kabla.
- Instalacja wymaga zgody administratora i przypisuje dostęp do wymiany danych kontu,
  które uruchomiło instalator efektu. Po przejściu ze starszej wersji wyłącz i ponownie
  włącz efekty, aby zaktualizować systemową kopię biblioteki i uprawnienia.

### Czysty głos w mikrofonie

Ten sam plik wpięty w mikrofon oddaje głos silnikowi i odbiera go oczyszczony o jedną porcję
później, czyli po 10 ms. Czas samego modelu dochodzi tak samo jak przy kablu.

- Dzieje się to raz, zanim Windows rozda dźwięk programom, więc czysty głos słyszą wszystkie.
- Gdy silnik nie działa, mikrofon działa zwyczajnie, bez oczyszczania i bez wyciszenia w programie.
- Głos idzie przez pamięć wspólną i nie jest nigdzie zapisywany.
- Efekt przeszedł testy we własnym procesie. **W prawdziwym mikrofonie nie był jeszcze włączany.**

### Wirtualne kable

Zakładka **Miks**, ramka „Wirtualne kable”, pokazuje kable w systemie. Każdemu nadajesz rolę (Gra,
Czat albo Mikrofon), a program podaje nazwę, którą trzeba wybrać w Discordzie lub w grze.
Rozpoznawane są [VB-CABLE](https://vb-audio.com/Cable/), jego pary A+B i C+D oraz AudioRelay.

Kabel jest potrzebny tylko do oczyszczania głosów rozmówców i do nagrywania osobnych ścieżek. Do
czystego głosu wystarczy efekt w mikrofonie.

Sterowniki kabli instaluje się osobno. Przycisk w zakładce **Miks** otwiera stronę
VB-Audio, gdzie znajdziesz pakiet i [warunki jego używania](https://vb-audio.com/Services/licensing.htm).

## Urządzenia

Pierwotna wersja SteelNgine oznaczała jako sprawdzone na sprzęcie **Arctis Nova Pro
Wireless** (`1038:12E0`), **Rival 5** (`1038:183C`) i **Apex 7 TKL** (`1038:1618`).
Polecenia pozostałych modeli pochodzą z dokumentacji społeczności. Zobacz
[zakres przeglądu integracji](../../docs/review-steel.md).

Zasady dla modeli niesprawdzonych:

- Zgodę dajesz osobno przy każdym urządzeniu albo raz dla wszystkich: zakładka **Program**,
  „Steruj nowymi modelami od razu”. Nowa mysz zachowuje wtedy ustawienia ze swojej pamięci,
  dopóki nie zmienisz w oknie czułości, odświeżania albo przycisków.
- Dopóki nie włączysz sterowania, program najwyżej odczytuje stan (na przykład baterię).
  Są dwa wyjątki. W stacjach rodziny Nova Pro, które mówią tym samym protokołem co sprawdzona,
  program od razu przejmuje pokrętło. Ekran stacji i klawiatury rysuje wtedy, gdy masz
  włączone sterowanie tym ekranem.
- Urządzeniom, których nie zna, nie wysyła niczego. Widać je w zakładce **Program**.
- Każdy model ma własne ustawienia, więc podłączenie innej myszy nie rusza poprzednich.

- **Słuchawki (46):** Arctis 1 Wireless, Arctis 1 Wireless Cyberpunk 2077, Arctis 1 Wireless
  Xbox, Arctis 1 Wireless Xbox Cyberpunk 2077, Arctis 5, Arctis 5 (2018), Arctis 7, Arctis 7
  (2019), Arctis 7+, Arctis 7+ Destiny 2, Arctis 7P, Arctis 7P+, Arctis 7X, Arctis 7X+, Arctis
  9, Arctis 9 (nowsza), Arctis GameBuds, Arctis GameBuds X, Arctis Nova 3, Arctis Nova 3P
  Wireless, Arctis Nova 3X Wireless, Arctis Nova 4, Arctis Nova 4X, Arctis Nova 5, Arctis Nova
  5X, Arctis Nova 5X White, Arctis Nova 7, Arctis Nova 7 Diablo IV, Arctis Nova 7 Gen 2,
  Arctis Nova 7 WoW, Arctis Nova 7P, Arctis Nova 7P Gen 2, Arctis Nova 7X, Arctis Nova 7X Gen
  2, Arctis Nova 7X White, Arctis Nova Elite, Arctis Nova Elite SNG, Arctis Nova Pro, Arctis
  Nova Pro Omni, Arctis Nova Pro Wireless, Arctis Nova Pro Wireless X, Arctis Nova Pro
  Wireless X White, Arctis Nova Pro Xbox, Arctis Pro + GameDAC, Arctis Pro Wireless, Siberia
  350.
- **Myszy (65):** Aerox 3, Aerox 3 Wireless, Aerox 3 Wireless CS2 Dragon Lore Edition, Aerox
  5, Aerox 5 Wireless, Aerox 5 Wireless Destiny 2 Edition, Aerox 5 Wireless Diablo IV Edition,
  Aerox 9 Wireless, Aerox 9 Wireless WOW Edition, Kana v2, Kinzu v2, Prime, Prime CS:GO Neo
  Noir Edition, Prime Mini, Prime Mini Wireless, Prime Rainbow 6 Siege Black Ice Edition,
  Prime Wireless, Prime+, Rival, Rival 100, Rival 100 (Dell China), Rival 100 Dota 2 Edition
  (Lenovo), Rival 100 Dota 2 Edition (retail), Rival 100 PC Bang, Rival 105, Rival 106, Rival
  110, Rival 3, Rival 3 (firmware v0.37.0.0), Rival 3 Gen 2, Rival 3 Wireless, Rival 3
  Wireless Gen 2, Rival 300, Rival 300 Acer Predator Edition, Rival 300 CS:GO Fade Edition,
  Rival 300 CS:GO Fade Edition (stm32), Rival 300 CS:GO Hyper Beast Edition, Rival 300 Evil
  Geniuses Edition, Rival 300 Fallout 4 Edition, Rival 300 HP OMEN Edition, Rival 300S, Rival
  310, Rival 310 CS:GO Howl Edition, Rival 310 PUBG Edition, Rival 5, Rival 5 Destiny Edition,
  Rival 500, Rival 600, Rival 600 Dota 2 Edition, Rival 650 Wireless, Rival 700, Rival 710,
  Rival 95, Rival 95 MSI Edition, Rival 95 PC Bang, Rival Dota 2 Edition, Sensei 310, Sensei
  TEN, Sensei TEN CS:GO Neon Rider Edition, Sensei [RAW], Sensei [RAW] CoD Black Ops II
  Edition, Sensei [RAW] Diablo III Edition, Sensei [RAW] Guild Wars 2 Edition, Sensei [RAW]
  Heroes of the Storm Edition, Sensei [RAW] World of Tanks Edition.
- **Klawiatury (17):** Apex (2014), Apex 3, Apex 3 TKL, Apex 350, Apex 5, Apex 7, Apex 7 TKL,
  Apex 9 Mini, Apex 9 TKL, Apex M750, Apex Pro, Apex Pro Gen 3, Apex Pro TKL, Apex Pro TKL
  2023, Apex Pro TKL Gen 3, Apex Pro TKL Wireless 2023, Apex Pro TKL Wireless Gen 3.
- **Podkładki (9):** QcK Prism Cloth 3XL, QcK Prism Cloth 4XL, QcK Prism Cloth 5XL, QcK Prism
  Cloth M, QcK Prism Cloth XL, QcK Prism Cloth XL Destiny, QcK Prism Cloth XL Destiny 2
  Lightfall, QcK Prism Cloth XL Neo Noir, QcK Prism Cloth XL Neon Rider.

Co potrafi dany model, zależy od niego. Okno pokazuje tylko to, co jest dostępne:

| Rodzaj | Zakres |
|---|---|
| Myszy | czułość i odświeżanie wszystkie; przyciski, światła, usypianie i bateria tam, gdzie znane są polecenia |
| Klawiatury | kolor każdego klawisza albo pasów (Apex 3, starsza Apex); ekran: Apex 5, 7, Pro, Pro TKL, Pro Gen 3 i bezprzewodowa Pro TKL Gen 3 |
| Słuchawki | własny głos, mikrofon, wyłączanie, dioda, ogranicznik, Bluetooth, redukcja hałasu, korektor w słuchawkach, bateria – zależnie od modelu |
| ChatMix z pokrętła | Nova Pro, Pro Omni, Elite, Nova 3 Wireless, 4, 5, 7 oraz Arctis 7+ |
| Podkładki | dwie strefy światła |

W Arctis 7 i 9 pokrętło miesza dźwięk samo, w nadajniku, więc program go nie używa. Czego
nie ma, bo polecenia nie są publicznie znane: makr zapisanych w klawiaturze, głębokości
zadziałania klawiszy Apex Pro, ekranu Apex Pro TKL 2023, ekranów Nova Elite i Pro Omni.

Dane myszy pochodzą z projektu [rivalcfg](https://github.com/flozz/rivalcfg) (WTFPL), a test
porównuje pakiety z jego pakietami. Wiedza o reszcie pochodzi z projektów
[HeadsetControl](https://github.com/Sapd/HeadsetControl),
[Linux-Arctis-Manager](https://github.com/elegos/Linux-Arctis-Manager),
[OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB) i
[apex-tux](https://github.com/not-jan/apex-tux); kod jest napisany od nowa.

## Światła

Klawiatura i mysz mają 33 efekty w czterech grupach, podkładki te same:

- **Spokojne:** stałe, przejście, oddech, zmiana kolorów, bicie serca, zorza, lawa, morze, plazma.
- **W ruchu:** tęcza, fala, pasy, kometa, skaner, wir, radar, ogień, gwiazdy, deszcz, burza.
- **Po naciśnięciu:** reakcja, kręgi, krzyż, tempo pisania, mapa używania. Mysz reaguje też na
  własne przyciski.
- **Do muzyki:** widmo, pasma, głośność, rytm basu, uderzenia basu, iskry.

Do tego wybierasz własne dwa kolory albo jeden z dziewięciu zestawów, kierunek i wielkość
wzoru, tempo i jasność. Efekty reagujące na klawisze pytają Windows tylko o to, czy klawisz jest
teraz wciśnięty. Mapa używania żyje w pamięci programu i znika po jego zamknięciu.

Błyski całej klawiatury w efektach bez muzyki mieszczą się w trzech na sekundę. Efekty do muzyki
idą za dźwiękiem, więc tego nie obiecują.

## Ekrany OLED

Na każdym ekranie układasz własne strony z 20 rodzajów elementów: godzina, data, zegar ze
wskazówkami, zegar binarny, napis, tytuł, wykonawca, postęp i czas utworu, liczba, pasek,
pierścień, wykres, bateria, widmo dźwięku, animacja, obraz lub GIF, ikona, ramka i linia. Możesz
zacząć od jednego z 26 szablonów. Zmiany od razu widać na urządzeniu.

Strzałki przesuwają element o piksel, z Shift o osiem. Delete usuwa, Ctrl+D powiela, Ctrl+Z cofa.

Ruch na ekranach:

- **Animacja** to element jak każdy inny: kot stukający razem z Tobą w klawisze, oczy, Matrix,
  gwiazdy, śnieg, deszcz, ogień, plazma, fale, tunel, kostka, gra w życie, fajerwerki, akwarium,
  pong, kardiogram i skaczący zegar.
- **Ruch** można dodać do dowolnego elementu: miganie, kołysanie, unoszenie, falowanie,
  odsłanianie, zakłócenia albo skok na basie.
- **Przejście między stronami:** przesunięcie, wjazd z dołu, zasłona, żaluzje, rozsypanie, koło.
- **Wygaszacz:** gdy nikogo nie ma, ekran gaśnie albo pokazuje wybraną animację. Zgaszony ekran
  zużywa się najwolniej.

## Oczyszczanie głosu

Model AI pracuje tylko wtedy, gdy jakiś program słucha mikrofonu i coś w nim słychać. Mikrofon
wyciszony własnym przyciskiem oddaje same zera, więc po sekundzie model odpoczywa.

- **DeepFilterNet3** jest wbudowany i liczy na procesorze. Dodaje około 10 ms.
- **NVIDIA** wymaga osobnej instalacji NVIDIA Audio Effects SDK z modelami 48 kHz. Folder wskazuje się w
  zakładce Mikrofon. Ta część powstała według dokumentacji i **nie była jeszcze uruchomiona**
  z prawdziwą biblioteką. Gdy zawiedzie, silnik sam wraca do DeepFilterNet3.

Silnik włącza mikrofon tylko wtedy, gdy wybrano kabel, włączono odsłuch albo otwarte jest okno
programu. Bez kabla wyciszenie w programie wycisza prawdziwy mikrofon w Windows.

## Czego program nie zmienia bez pytania

Mysz, światła, ekrany i domyślne urządzenia Windows są nietknięte, dopóki ich nie włączysz.
Po zamknięciu silnika głośności programów, ekran stacji i światła klawiatury wracają do
poprzedniego stanu. Głośności są też zapisane w `glosnosci.json` na wypadek awarii.

## Znane ograniczenia

- Gdy program nagle się zamknie, przyczyna trafia do pliku `steelngine.awaria.txt` albo
  `steelngine-engine.awaria.txt` obok niego.
- Efekty świetlne rysuje silnik na żywo, więc po jego zamknięciu urządzenia wracają do efektów
  z własnej pamięci. Mysz robi to dopiero po ponownym podłączeniu.
- Makro działa, gdy silnik działa, i nie uruchomi się z wciśniętym Shift, Ctrl lub Alt.
- Ikony GameSense nie są rysowane, a zamiast pełnego języka GoLisp działają tylko odwołania
  do pól zdarzenia.

## Budowanie

Uruchamiaj polecenia z głównego katalogu repozytorium NGineHub.

```powershell
cargo build --locked --release -p steelngine -p steelngine-engine -p steelngine-effect
cargo test --locked -p steelngine-core -p steelngine-engine -p steelngine-effect -p steelngine
cargo run --locked -p ngine-oled --example podglad -- podglad.png
```

Ostatnie polecenie zapisuje podgląd szablonów ekranów w pliku PNG. Potrzebne są Rust
i Visual Studio Build Tools. Gdy ścieżka do projektu jest bardzo długa,
ustaw krótki `CARGO_TARGET_DIR`, bo linker zgłosi błąd LNK1104.

| Folder | Zawartość |
|---|---|
| `integrations/steel/core` | opisy modeli i komendy, ustawienia urządzeń, korektor i protokół komunikacji z silnikiem |
| `integrations/steel/engine` | silnik działający w tle |
| `integrations/steel/panel` | interfejs integracji w hubie i oddzielnym oknie |
| `integrations/steel/effect` | korektor i czysty głos wewnątrz Windows |
| `core/runtime` | współdzielone efekty, czas, klawisze, szum i opis ekranów w modułach `effects`, `moment`, `keys`, `noise` i `oled` |
| `core/oled` | rysowanie stron ekranów dla okna i silnika |
| `core/ui` | wspólne elementy interfejsu |

## Diagnostyka

Polecenia działają w wersji deweloperskiej (`cargo run -p steelngine-engine -- …`):

| Polecenie | Działanie |
|---|---|
| `--urzadzenia` | lista urządzeń dźwiękowych |
| `--programy <wyjście>` | co gra na wyjściu i jak głośno |
| `--sprzet` | podłączone urządzenia SteelSeries i ich kolekcje HID |
| `--kable` | wirtualne kable i poziomy na obu końcach |
| `--efekt <wyjście> <sekundy>` | poziomy programów i strumieni efektu |
| `--opoznienie <kabel> <słuchawki>` | mierzy opóźnienie drogi przez kabel |
| `--ton <wyjście> <sekundy> [poziom]` | gra cichy ton |
| `--nagraj <mikrofon> <sekundy> <plik.wav>` | nagrywa próbkę |
| `--glos <plik.wav> [folder SDK]` | czyści próbkę każdym silnikiem i mierzy czas |
| `--odczyty` | muzyka, obciążenie komputera i czas bez ruchu |
| `--quit` lub `--zakoncz` | zamyka działający silnik i czeka na zamknięcie połączenia do 10 sekund |
