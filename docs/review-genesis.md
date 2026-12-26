# GeneNgine na Windows

GeneNgine zapisuje ustawienia w pamięci myszy i klawiatur Genesis. Zestawy słuchawkowe, mikrofony i część modeli tylko rozpoznaje.

| Urządzenie | USB | Co można ustawić | Odczyt z urządzenia |
| --- | --- | --- | --- |
| Zircon XIII | `25A7:FA7B`, `25A7:FA7C` | 8 poziomów DPI z kolorami, odpytywanie, wysokość odrywania, debounce, prostowanie ruchu, uśpienie, podświetlenie, przyciski | tak |
| Xenon 770 | `258A:0027` | 6 poziomów DPI z kolorami, odpytywanie, podświetlenie, przyciski | tak |
| Zircon 500 | `248A:5B2E`, `248A:5B2F`, `331A:5024` | 8 poziomów DPI z kolorami, odpytywanie, wysokość odrywania, debounce, uśpienie, podświetlenie, przyciski | tylko aktywny poziom, liczba poziomów i bateria |
| Xenon 200 | `258A:1007` | podświetlenie | tak |
| Thor 300 RGB | `258A:0090` | podświetlenie | nie |
| Thor 303 TKL | `331A:500E` | podświetlenie | nie |
| Thor 404 TKL | `331A:501C`, `331A:501B` | podświetlenie, tryb gry i blokady klawiszy | nie |
| Zircon 500 G2, 660, 660 Pro | `331A:503C`, `331A:502D`, `331A:502E` | nic, panel pokazuje baterię | tylko bateria |
| Zircon 880 Pro 8K | `331A:5032`, `331A:503F` | nic, panel pokazuje baterię | tylko bateria |

Pełna lista jest w [katalogu](../integrations/genesis/src/catalog.rs). Protokół Zircona XIII opisuje [Compx](protocols/compx.md), a pozostałe są w modułach [protocols/](../integrations/genesis/src/protocols/).

Gdy urządzenie nie oddaje ustawień, program pamięta ostatni własny zapis w `%LOCALAPPDATA%\NGineHub\genesis`. Panel uprzedza, że nie są to wartości z urządzenia.

## Trwałość

- Zircon XIII, Xenon 770, Thor 303 TKL i Thor 404 TKL zapamiętują ustawienia według autorów źródeł.
- Xenon 200 i Thor 300 RGB: OpenRGB oznacza zapis jako automatyczny, ale nikt nie opisał próby z odłączeniem.
- Zircon 500: instrukcja wymienia wbudowaną pamięć, ale próby z odłączeniem też nie ma.

Panel ostrzega o tym przy trzech ostatnich.

## Dlaczego nie ma kolorów z programu

Wspólne efekty wysyłamy tylko wtedy, gdy nie zapisują pamięci urządzenia. Żaden model Genesis nie spełnia dziś tego warunku albo nikt tego nie sprawdził.

Thor 230 ma wprawdzie ulotne klatki kolorów (raport `08`), ale widać je tylko w trybie statycznym. Jego włączenie zostaje w pamięci i zastępuje zapisany efekt oraz ustawienia pozostałych. Poprzednich nie da się odczytać ani przywrócić, a wspólne RGB robiłoby to bez pytania. Nie dodawaj tej obsługi, dopóki ktoś nie znajdzie sposobu bez zapisu. Kolory klawiszy z raportu `06 09` też trafiają do pamięci trwałej.

## Skutki uboczne zapisu

- Thor 303 TKL przyjmuje efekt tylko z całą tabelą klawiszy. Zapis najpewniej przywraca fabryczne działanie klawiszy zmienionych w programie Genesis.
- Thor 404 TKL przy zapisie podświetlenia traci kolory pojedynczych klawiszy i ustawienia pozostałych efektów.
- Zircon 500 przyjmuje wszystkie poziomy DPI naraz, a czas uśpienia razem z wyłączeniem gaszenia światła podczas ruchu.

O każdym z nich panel uprzedza przy przycisku zapisu.

## Wspólne numery USB

Numery `25A7`, `248A`, `258A`, `30FA`, `0BDA`, `28F8` i `35DE` nie należą do Genesis. Panel pokazuje wtedy nazwę z USB i model ze znakiem zapytania. Przed odczytem i zapisem ustawień program sprawdza:

| Mysz lub klawiatura | Warunek |
| --- | --- |
| Zircon XIII | CID `0E` i MID `02` |
| Zircon 500 | oznaczenie `M147` lub `M137` i czujnik `25` |
| Xenon 770 | oprogramowanie `3110` |
| Xenon 200 | raport `04` ma 154 bajty, a `08` ma 9 |
| Thor 300 RGB | nazwa USB zawiera „Thor 300” |

Thor 300 RGB nie ma pewniejszego znaku. Pod numerem `258A:0090` widziano też klawiaturę innej marki z ogólną nazwą „Mechanical Keyboard”. Jeśli prawdziwy Thor 300 przedstawia się tak samo, program go rozpozna, ale nie połączy się z nim. Potrzebujemy nazwy USB od właściciela.

## Tylko rozpoznawane

| Model | Powód |
| --- | --- |
| Thor 230 | kolory z programu nadpisałyby zapisany efekt, a zapis ustawień wymaga bloków, których w całości nikt nie opisał |
| Thor 210 RGB | źródło wysyła przypadkowe bajty i nie wie, czy zapis jest trwały |
| Thor 303 `331A:5018`, `331A:500D`, `331A:5019` | nikt nie sprawdził, czy mają protokół Thora 303 TKL |
| Thor 230 Lite, 300 bez RGB, 404 `331A:5035`, 660 | brak opisu protokołu |
| Krypton 510, Xenon 220 G2, kabel Zircona 660 Pro | brak opisu protokołu |
| Neon 764, Neon XV, Toron 706, HX88 | brak opisu protokołu |
| Radium 250, 350D i 600 G2 | brak opisu protokołu |

Modeli `331A:5001`, `5002`, `5008`, `550B` i `5519` nie znamy, więc panel podaje ich nazwę z USB. Połączeń Bluetooth i gamepada Mangan 300 program nie wykrywa.

## Źródła

- [zircon](https://github.com/Made47/zircon) (MIT), Zircon XIII.
- [zircon500-linux-cli](https://github.com/cukierbezsoli/zircon500-linux-cli), sprawdzony przez autora kablem, i opis pokrewnej myszy [inphic-in9](https://github.com/fallenyang/inphic-in9) (MIT).
- [Genesis-Xenon770-linux](https://github.com/henick408/Genesis-Xenon770-linux) (MIT) i [libratbag](https://github.com/libratbag/libratbag) (MIT).
- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), Xenon 200 i Thor 300 RGB. Wzięliśmy tylko opis bajtów.
- [mjolnir](https://github.com/baierjan/mjolnir) (MIT), Thor 300 RGB.
- [Genesis-Thor-303-TKL-Linux](https://github.com/DanFormerly/Genesis-Thor-303-TKL-Linux) (MIT), sprawdzony po odłączeniu klawiatury. Z niego pochodzi tabela klawiszy.
- [thor-404-controller](https://github.com/rrivvi/thor-404-controller) (Unlicense), sprawdzony na `331A:501C`, oraz [404tkl-rust](https://github.com/Zenypher/404tkl-rust), który opisuje te same pakiety na `331A:501B`.
- [thor230-rgb](https://github.com/tparzonka/thor230-rgb), opis protokołu Thora 230 sprawdzony przez autora na klawiaturze. Na nim opiera się decyzja, żeby jej światłami nie sterować.
- [Wireless-Device-Battery-Monitor](https://github.com/ferloom/Wireless-Device-Battery-Monitor) i [battery-hub](https://github.com/battery-hub/battery-hub), bateria. Zircon 500 G2 i 660 Pro nie były sprawdzone.

## Ograniczenia

- Działanie sprawdziliśmy na urządzeniach udawanych w testach. Nie mieliśmy fizycznego egzemplarza.
- Xenon 770 ma potwierdzony wzór czułości do 6200 DPI. Wyższe wartości z myszy widać jako „Inne” i zostają bez zmian, dopóki nie wybierzesz innej.
- Aktywnego poziomu Xenona 770 nie zmieniamy, bo program producenta też go nie zapisuje.
- Makra, serie kliknięć i skróty z kilkoma klawiszami zostają bez zmian tam, gdzie da się je odczytać. Nowych nie tworzymy.
- Klawiszy Thora 404 nie zmieniamy. Zapis zastępuje całą tabelę, a poprzedniej nie da się odczytać.
- Kodów parowania, kasowania pamięci, przywracania ustawień fabrycznych i aktualizacji oprogramowania nie ma w kodzie. Pilnują tego testy.
- Gdy mysz jest podłączona kablem, program ukrywa jeden odbiornik tego samego modelu.

Testy uruchomisz poleceniem `cargo test --locked -p genesis --lib`.
