# NGineHub po przebudowie interfejsu

Porównanie pokazuje zmiany między `36a75a2` a [NGineHub 0.4.4](v0.4.4.md) w hubie, programach marek, wspólnych bibliotekach i adapterach. Nie weryfikowano instalatora ani wydania na fizycznych urządzeniach.

## Widoki GPUI

Zrzuty pochodzą z programu `preview` na Windows. Wersję wyjściową zbudowano z oddzielnego archiwum kodu. W kolumnie „Wersja wyjściowa” zachowano siedem historycznych widoków i przykład błędu z wersji pośredniej. Pozostałe zrzuty pokazują 0.4.4. Scenariusze korzystają z przykładowego sprzętu i odizolowanych ustawień. W kilku parach zmieniają się też język, możliwości urządzenia lub sposób wejścia do panelu.

| Czynność | Wersja wyjściowa | Po zmianie |
| --- | --- | --- |
| Otwarcie huba | [Lista urządzeń](images/ux/before.png) | [Dashboard](images/ux/dashboard-final.png) |
| Rozróżnienie dwóch myszy w oknie 980 × 580 | [Przed](images/ux/before-twins.png) | [Po](images/ux/narrow-final.png) |
| Ustawienia klawiatury | [Przed](images/ux/before-device.png) | [Pogrupowane zadania](images/ux/device-new.png) |
| Przypisanie klawisza | [Układ przycisków](images/ux/before-bind.png) | [Obudowa, klawisze, zakres i akcja](images/ux/binding-new.png) |
| Przypisanie przycisku myszy | [Przed](images/ux/before-mouse.png) | [Wspólny edytor](images/ux/mouse-new.png) |
| Podświetlenie stanowiska | [Przed](images/ux/before-rgb.png) | [Studio RGB](images/ux/rgb-final.png) |
| Ustawienie pozycji urządzenia | [Przed](images/ux/before-layout.png) | [Układ 2D](images/ux/layout-new.png) |
| Pierwsze próbki CPU na okrągłym ekranie | [Błąd w wersji pośredniej](images/ux/color.png) | [Wartość i linia pomiarów](images/ux/round-final.png) |

### Dashboard

Początkowy układ pokazuje urządzenia, Studio RGB, szybkie akcje i dostępne baterie. Pasek tytułowy zachowuje wskaźnik baterii. Boczne menu rezerwuje szerokość dla nazwy urządzenia. Żaden wykres systemowy nie jest wymagany na starcie.

[Edycja pulpitu](images/ux/edit-final.png) pozwala przeciągać nagłówki, zmieniać szerokość w zakresie od jednej do trzech kolumn, używać przycisków zamiast przeciągania, przypinać urządzenia oraz dodawać i usuwać widżety. Siatka zwęża się razem z oknem. Użytkownik może anulować szkic, przywrócić ustawienia początkowe lub zapisać układ w `dashboard.json`. [Przykład z pomiarami](images/ux/data-final.png) używa danych demonstracyjnych.

### Narzędzia → Ekrany

![Wspólny edytor i wykres CPU na okrągłym ekranie](images/ux/round-final.png)

Ten sam edytor obsługuje [OLED 128 × 40](images/ux/mono-final.png), [prostokątny LCD](images/ux/rect-final.png), [kilka ekranów](images/ux/multi-new.png) i [małe okno z niemieckimi etykietami](images/ux/small-de-650.png). Przycisk w panelu urządzenia otwiera tę samą trasę z wybranym wyświetlaczem. Podgląd, warstwy, miniatury stron i ustawienia obrazu korzystają z jednego projektu dla danego ID. Można przesuwać warstwy, zmieniać rozmiar, korygować pozycję strzałkami, cofać, powielać i porządkować strony. Szkice pozostają dostępne przy przełączaniu ekranów.

ScreenNGine rysuje w fizycznej rozdzielczości. Na ekranach jednobitowych litery, cyfry i linie mają pełne piksele. Dithering zachowuje półtony w obrazach. Na kolorowych panelach dostępne są m.in. gradienty, animowana zorza i multimedia. Maska okrągłego LCD działa na klatce wyjściowej. Obrys zaznaczenia pełnej powierzchni w edytorze jest okrągły.

Pionowa przerywana kreska w wersji pośredniej powstawała z kilku wąskich słupków historii CPU. Brak danych ma teraz oznaczenie „—”. Pierwszy pomiar jest liczbą, a po drugim pojawia się linia na całej szerokości wykresu. Przy dostatecznej ilości miejsca etykieta z bieżącym wynikiem zostaje obok. Oba renderery korzystają z tej samej historii i skali. Brak próbki lub przerwa od pięciu sekund przerywa serię.

**Zgodność ze starszymi ustawieniami**. [Import OLED](screen-oled.md) zachowuje oryginalny plik. Wymaga jednoznacznego urządzenia danej roli i braku istniejącego projektu dla jego ID. Przenosi treści i geometrię w granicach wspieranego formatu. Nie odtwarza wszystkich stylów ani automatycznego przełączania stron. Warto przejrzeć aktywną stronę i liczbę pominiętych elementów. Sterowanie i zgody pozostają wyłączone w importowanym szkicu. Aby zezwolić aplikacjom lokalnym na korzystanie ze starszego OLED SDK, wybierz wyświetlacz, włącz **Używaj ScreenNGine → Wyświetlanie → Treści aplikacji (OLED SDK)** i kliknij **Zastosuj**. Zgoda dotyczy konkretnego ekranu. SDK sprzed migracji obsługuje tylko główne urządzenie każdej roli.

### Pozostałe powierzchnie

- [Audio](images/ux/audio-new.png), [korektor](images/ux/eq.png), [ChatMix](images/ux/mix-final.png) i [mikrofon](images/ux/microphone.png) używają wspólnych kontrolek dźwięku. Pozycja środkowa ChatMix ma podpis „Równo”. Podgląd korektora pokazuje również stan braku biblioteki efektu.
- [Kierownica i pedały](images/ux/wheel.png) rozróżniają rzeczywiste zero i [oczekiwanie na pierwszy pomiar](images/ux/wheel-missing.png).
- [Błąd odczytu konfiguracji lamp](images/ux/network.png) zachowuje plik użytkownika i daje możliwość ponowienia odczytu. Błędy połączenia i zapisu zawierają kontekst wykonywanej operacji.

## Granice systemu i odstępstwa wykryte podczas prac

Szczegóły znajdują się w [umowie warstw](ui-architecture.md), [instrukcji dla autorów](integrations.md), [przeglądzie wejść i adapterów](ui-review-independent.md) oraz [niezależnym przeglądzie 19 integracji](ui-review-final.md). Dwa ostatnie dokumenty opisują stan w chwili przeglądów. Poniżej uwzględniono także poprawki wprowadzone po nich.

| Obszar | Wykryte odstępstwo lub ryzyko | Zmiana |
| --- | --- | --- |
| Rejestr i historia | Wybór według kategorii lub nazwy mógł pominąć egzemplarz | Wspólny katalog z jednego skanu, zachowanie identyfikatora przy nawigacji, rozróżnienie kopii i stanu odłączenia |
| Składanie paneli | Publiczne ścieżki osadzenia dowolnego widoku, rysowanie przekazywane w danych urządzenia | Ograniczony dostęp do konstruktorów `PanelView` i `Content`, typowane źródła i `Controller`, usunięty wariant `Picture::Drawn` |
| Klawiatury, myszy, profile, makra i gry | Osobne reprezentacje tej samej geometrii oraz mylący zakres przypisania | Wspólna scena, lista przy braku geometrii, warstwy, wybór akcji i opis sterowania jednym urządzeniem lub całym systemem |
| Ustawienia i LED | Utrata szkicu, niejednoznaczny stan po błędzie, niezależne reguły kanałów | Wspólne odzyskiwanie zmian i jawny ponowny odczyt, kontrola limitów i konfliktów. Brak samoczynnego powtórzenia zapisu do sprzętu |
| Narzędzia i system | Własne elementy dźwięku, sterowania kierownicą, lamp, serwisu, wybór folderu NVIDIA i akcje powłoki w Steel | Komponenty w `core/ui`, dialogi i otwieranie adresów poprzez wspólne mechanizmy, zasobnik i czynności systemowe w core |
| Ekrany | Konkurencyjne edytory OLED i LCD, lokalne zegary Corsair i Life, osobna ścieżka zdjęć | Jeden edytor GPUI, składanie klatek w ScreenNGine, także obrazu zastępczego w `screen/fallback.rs`. Sterowniki zajmują się transmisją i formatem raportów |
| Źródła danych | Osobny odczyt GPU w Steel, utrata częściowych pomiarów przez starsze API, pomylenie VRAM z obciążeniem GPU, skala procentowa dla temperatur | Wspólna telemetria na żądanie, rozdzielne pola pomiarów i wspólne skale. Testy obejmują samą temperaturę, różne odczyty GPU i VRAM, brak VRAM i wartości ponad 100 °C |

Dashboard i ekrany współdzielą modele `Metric`, `Snapshot`, `Reading` i `History`. Procesy mogą współdzielić jednego producenta na grupę czujników. W razie braku pamięci współdzielonej proces może odczytywać dane lokalnie. Baterie pochodzą z monitora urządzeń. Rysowanie kart GPUI i przygotowanie pikseli na ekran mają osobne implementacje.

Po przeglądzie ponownie sprawdzono przeniesienie zegarów, dialogu i wywołania systemowego oraz przekazywanie niezależnych pól GPU. Nie zidentyfikowano pozostałego osobnego drzewa GPUI integracji. Niewidoczne okno obsługi DirectInput jest częścią sterownika. Kontrola widoczności typów i zależności działa przy kompilacji. Dodatkowy skrypt w CI obejmuje manifesty, wybrane kontrakty i wzorce zabronionego kodu. Sam skan nie wykrywa dowolnej implementacji rysowania w kodzie generowanym.

## Weryfikacja

### Wydanie 0.4.4

W Windows polecenie `cargo test --workspace --locked --offline --no-fail-fast` zakończyło się wynikiem 2630 zaliczonych testów i 33 pominiętych. Skrypt `scripts/test-languages.ps1` sprawdził wersje PL, EN, DE i FR. W każdej zaliczono 2585 testów, a 33 pominięto. Zestawy testów częściowo się pokrywają.

Kontrola architektury objęła 36 pakietów. Przeszło też 57 testów skryptów Pythona oraz kontrole formatowania i Clippy z `-D warnings`. W dwóch rozmiarach podglądu sprawdzono 1508 różnych znaczników na rysunkach urządzeń. Taki test pozwala wykryć znacznik poza obrysem. Weryfikacja położenia fizycznych przycisków i diod wymaga osobnego porównania ze sprzętem.

### Wyniki z etapu przebudowy interfejsu

| Zakres | Wynik |
| --- | --- |
| Windows, `cargo test --workspace --locked --offline --no-fail-fast` | 2367 zaliczonych, 32 pominięte |
| Windows, `scripts/test-languages.ps1` | PL, EN, DE i FR, w każdym języku 2326 zaliczonych, 32 pominięte |
| Debian w WSL, 18 pakietów z zestawu Linux | 1363 zaliczone, 19 pominiętych |
| Po usunięciu baterii z bocznego menu | 319 testów `ngine-ui` na Windows, kompilacja podglądu na Windows i w WSL, odświeżone zrzuty z urządzeniami |
| Architektura | 36 pakietów, bez zgłoszonych naruszeń, 11 testów kontrolera |
| Format i białe znaki | `cargo fmt --all -- --check` i `git diff --check` |
| `cargo clippy --workspace --locked --offline --all-targets` | Bez błędów. Pozostały ostrzeżenia, m.in. dotyczące typu listy akcji i iteracji po pikselach |

Testy Windows korzystały z tymczasowego profilu oraz dostępu do lokalnego IPC. W WSL kompilator Rust 1.98 wymagał lokalnego włączenia `drop_guard` i `trim_prefix_suffix` wyłącznie dla zależności GPUI przez wrapper kompilatora. Obejście nie jest częścią konfiguracji projektu. Nie testowano reguł udev ani ARM. Liczby dla poszczególnych zestawów częściowo się pokrywają.

Na Windows uruchom `cargo run --locked -p nginehub --example preview -- --panels --pl`. Do `--panels` możesz dodać `--open`, `--bindings`, `--mouse`, `--audio`, `--screens`, `--screens --round`, `--screens --lcd` lub `--screens --multi`. Małe okno z edytorem OLED pokazuje scenariusz `--panels --screens --de` w rozmiarze 980 × 650.

Inne scenariusze zastępują cały zestaw argumentów po `--`. Widok edycji pulpitu uruchamia `--dashboard-edit --dashboard-data`, a mapę z płytą główną i kartą graficzną `--layout --desk-demo --pc`. Osobne przykłady to `--rgb --desk-demo`, `--twins`, `--wheel`, `--wheel-missing`, `--equalizer`, `--microphone`, `--mix` i `--network-error`.

### Koszt przygotowania klatki

Polecenie `cargo run -p ngine-core --locked --offline --example screen_bench` mierzy 60 wywołań po rozgrzaniu dla stałego napisu i 60 dla zmiany tekstu w każdej klatce. Kolorowe przykłady zawierają gradient. Czasy w mikrosekundach pochodzą z kompilacji debug na Windows podczas innych prac na komputerze.

| Panel | Bajty RGB | Stała klatka p50 / p95 | Zmiana p50 / p95 |
| --- | ---: | ---: | ---: |
| OLED 128 × 40 | 15 360 | 2 / 2 | 714 / 878 |
| LCD 320 × 240 | 230 400 | 8 / 10 | 12 444 / 15 171 |
| Okrągły LCD 480 × 480 | 691 200 | 14 / 26 | 56 565 / 97 165 |

Pomiar obejmuje składanie obrazu w pamięci. Nie obejmuje GPUI, dekodowania filmu, transferów USB ani obciążenia silników pracujących równocześnie. Najdroższa była pełna zmiana obrazu 480 × 480. Bez porównania identycznych scen w dwóch wydaniach zoptymalizowanych nie można potwierdzić braku regresji.

### Granice weryfikacji

Pozostają próby na rzeczywistych OLED i LCD, transmisja do kilku identycznych urządzeń, utrata połączenia podczas zapisu i przejęcie sterowania przez drugi proces. Nie przeprowadzono pełnego przejścia przez wszystkie interakcje myszą, klawiaturą i nawigacją przestrzenną ani prób przy różnych skalach DPI. Nie każda funkcja ma parę zrzutów, w szczególności edytor kanałów LED, profile gier i diagnostyka. Nie potwierdzono osobnego zestawu 93 testów Astra wspomnianego w materiale przeglądowym. Dokument opisuje zakres sprawdzony lokalnie.
