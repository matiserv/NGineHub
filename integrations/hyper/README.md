# HyperNgine

Lekki zamiennik NGENUITY dla urządzeń HyperX. Rust + [GPUI](https://gpui.rs).

Pierwotny projekt miał potwierdzenie sprzętowe tylko dla QuadCast 2. Resztę odtworzono z komend NGENUITY 2.35.
Opisy modeli są w `src/models.rs`. Zobacz [przegląd kodu i weryfikację modeli](../../docs/review-hyper.md).

Program nie zna komend aktualizacji oprogramowania ani przywracania ustawień fabrycznych. Pilnuje tego
test, który przepuszcza każde polecenie przez każdy model.

## Mikrofony

| Model | Wyciszanie | Charakterystyka | Filtr | Podświetlenie |
|---|---|---|---|---|
| QuadCast 2 | tak | 4, z programu | tak | czerwone |
| QuadCast 2 S | tak | 4, z programu | tak | kolorowe, 108 diod |
| QuadCast S | przez Windows | 4, tylko pokrętłem | nie | kolorowe |
| DuoCast | tak | 2, z programu | tak | kolorowe |
| SoloCast | tak | nie | nie | nie |

## Słuchawki

Głośność i czułość mikrofonu wszędzie reguluje Windows. „Windows” w kolumnie wyciszania oznacza, że
słuchawki nie mają na to polecenia.

| Model | Bateria | Wyciszanie | Odsłuch głosu | Wyłączanie po bezczynności |
|---|---|---|---|---|
| Cloud II Wireless | tak | Windows | tak | tak |
| Cloud II Wireless DTS | tak | tak | tak | tak |
| Cloud II Core Wireless, Cloud III Wireless, Cloud III S Wireless | tak | tak | tak | tak |
| Cloud Alpha Wireless | tak | tak | tak | tak |
| Cloud Stinger 2 Wireless | tak | Windows | tak | tak |
| Cloud Flight S | tak | Windows | tak | nie |
| Cloud Flight 2 (z podświetleniem) | tak | Windows | nie | tak |
| Cloud Flight Wireless, Cloud MIX Buds | tak | Windows | nie | nie |
| Cloud Mix 2 (z tłumieniem otoczenia) | tak | tak | tak | nie |
| Cloud Mix Buds 2 (z tłumieniem otoczenia) | tak | tak | nie | nie |
| Odbiornik wbudowany w laptop | tak | tak | tak | tak |
| Cloud III na kablu | nie | Windows | tak | nie |
| Cloud Alpha S, Stinger S, Stinger Core 7.1, Stinger Core Wireless | nie | Windows | nie | nie |

## Myszy, podkładki, klawiatury

| Model | Podświetlenie | Rozdzielczość | Bateria |
|---|---|---|---|
| Pulsefire Haste 2, Saga | tak | tak | nie |
| Pulsefire Haste 2 Wireless, Mini, Pro, S, Core Wireless | tak | tak | tak |
| Pulsefire Saga Pro, Fuse Wireless | tak | tak | tak |
| Pulsefire Dart, Haste Wireless | tak | tak | tak |
| Pulsefire FPS Pro (nowsza wersja) | tak | tak | nie |
| Pulsefire Surge, Raid, Core, Haste, FPS Pro (starsza) | tak | nie | nie |
| Pulsefire Mat RGB, FURY Ultra | tak | | |
| Alloy Origins, Origins Core, 60, 65, Elite RGB, Elite 2, FPS RGB, Rise, Rise 75 | tak | | nie |
| Alloy Rise 75 Wireless | tak | | tak |

Rozdzielczość ustawia się tylko na czas działania programu i nie trafia do pamięci myszy. Makr
i zmiany przypisania klawiszy nie ma.

### Kilka urządzeń tego samego modelu

W hubie wybierz konkretną mysz, klawiaturę lub podkładkę na liście rozpoznanych urządzeń.
W samodzielnym HyperNgine przy identycznych modelach pojawia się lista z numerami.
Numer na liście może się zmienić po odłączeniu. Ustawienia DPI i RGB są przypisane
do identyfikatora USB, a w pliku `hyperngine.ini` zapisujemy jego skrót.
Starsze ustawienia wspólne dla modelu stanowią punkt wyjścia dla każdej sztuki.

Bez numeru seryjnego Windows może wiązać profil z portem. Kabel i odbiornik radiowy
mają osobne identyfikatory i mogą pojawić się jako dwa wpisy. Jednoczesna obsługa
kilku identycznych mikrofonów lub słuchawek pozostaje ograniczona do jednej sztuki
ze względu na niezależne identyfikatory urządzeń audio w Windows.

### Wspólne RGB i lokalne tło

Wspólne RGB obejmuje tylko sprzęt widoczny na zapisanej mapie 2D. Ukrycie urządzenia
przywraca jego lokalny tryb. Przy ustawieniu fabrycznym HyperNgine przestaje wysyłać
kolory. Pokazanie urządzenia ponownie dołącza je do synchronizacji.

W trybach oddychania, fali i Biurka możesz ustawić osobno kolor efektu i tła.
Pasek pod nimi pokazuje jeden cykl lokalnej animacji. Kolory zapisują się w profilu
urządzenia, także gdy jest ono chwilowo sterowane przez Wspólne RGB. Czarne tło
zachowuje wygaszanie ze starszych profili. Jednobarwne diody nie mają wyboru barw.

### Dwie strefy

W panelu urządzenia wybierz stałe światło albo animację i włącz **Dwie strefy**.
Na QuadCast 2 osobno przyciemnisz górę i dół czerwonego oświetlenia.
W mikrofonach RGB ustawisz też dwa kolory. Na klawiaturze strefy odpowiadają
lewej i prawej części. W pozostałych modelach podział wynika z mapy diod.
Opcja jest dostępna na urządzeniach z diodami w obu częściach mapy.

Główna jasność działa na obie strefy. Przy 50% jasności urządzenia oraz 50%
jasności strefy ta część świeci na 25%. Wyciszenie mikrofonu wygasza obie.
Ustawienia stref wracają po wyłączeniu wspólnego RGB.

## Czego brakuje

- **Alloy MKW100**: kolor trzeba by zapisywać w pamięci klawiatury przy każdej zmianie.
- **Haste 2 Core na kablu**: NGENUITY też jej nie obsługuje.
- **Odbiornik 3 w 1 (TIO)**: kilka urządzeń za jednym odbiornikiem wymaga osobnego adresowania.
- **Rozdzielczość starszych myszy**: wymaga zapisania całego profilu w myszy.

Zamknięcie okna chowa program do zasobnika. Kończy go dopiero „Zakończ” z menu ikony.

## Kompilacja

Wymaga Rusta i Visual Studio Build Tools (C++).

```powershell
cargo build --release -p hyperngine
cargo test -p hyperngine
```

Samodzielny program to `target/release/hyperngine.exe` w katalogu roboczym NGineHub.
[Wspólny instalator](../../installer/setup.nsi) instaluje aplikacje dla bieżącego
użytkownika. Przy aktualizacji zamyka panel poleceniem `hyperngine.exe --quit`.
Autostart włącza się w panelu. Obie wersje korzystają z pliku `hyperngine.ini`
obok programów.

Jeśli linker zgłasza `LNK1104`, ścieżka projektu jest za długa dla Windows (limit 260 znaków).
Przenieś projekt płycej albo ustaw `CARGO_TARGET_DIR` na krótki katalog.

## Co gdzie jest

| Plik | Rola |
| --- | --- |
| `src/models.rs`, `src/layouts.rs` | obsługiwane modele i położenie ich diod |
| `src/devices.rs` | z czego składa się opis modelu |
| `src/protocol.rs`, `src/protocol/` | polecenia na bajty, bajty na stan |
| `src/hid.rs` | podłączanie i rozmowa z urządzeniami |
| `src/lighting.rs` | wysyłka klatek z efektami rdzenia |
| `src/audio.rs` | czułość i głośność przez Windows Core Audio |
| `src/config.rs` | plik ustawień obok programu, autostart |
| `src/hub.rs` | wspólny stan wszystkich urządzeń |
| `src/ui.rs`, `src/tray.rs` | okno i zasobnik |
| `src/widgets.rs`, `../../core/ui/` | kontrolki i ikony |
| `../../installer/` | wspólny instalator NSIS |

## Protokół

Bajty wszystkich rodzin urządzeń są w `src/protocol/` i `src/lighting.rs`, a ich znaczenie sprawdzają
testy w tych samych plikach. Poniżej mikrofony.

**QuadCast 2, QuadCast 2 S, DuoCast, SoloCast.** Zapis to `raport polecenie wartość`, a polecenie
z bitem `80` odczytuje stan. Raport ma numer `77` (QuadCast) albo `66` (DuoCast, SoloCast).

| Polecenie | Znaczenie |
| --- | --- |
| `05` | charakterystyka |
| `06` (SoloCast `01`) | wyciszenie: 0 lub 1 |
| `07` | filtr górnoprzepustowy: 0 lub 1 |

Nowsza wersja SoloCast: zapis `30 81 n`, odczyt `30 01`, odpowiedź `03 00 n`.

**QuadCast S** tylko zgłasza stan: `05 10 n` (0 to wyciszony) i `05 11 n` (charakterystyka).

**Podświetlenie, dwie strefy.** Każda klatka to dwa raporty funkcji:

```
04 F2 00 00 00 00 00 00 01
81 R G B 81 R G B
```

**Podświetlenie, QuadCast 2 S.** Raporty wyjściowe: `44 01 06`, a potem sześć pakietów
`44 02 <numer> 00` z kolorami kolejnych 20 diod.
