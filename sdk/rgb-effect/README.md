# NGineHub RGB Effect SDK

Napisz własny efekt świetlny w zwykłym pliku tekstowym. Skrypt odpowiada na jedno pytanie: **jaki kolor ma dane miejsce na biurku w tej chwili?** NGineHub zadaje je dla całej mapy 2D i rozsyła wynik do klawiatur, myszy, podkładek, pasków i podzespołów wszystkich marek.

Wystarczy Notatnik. Nie trzeba nic kompilować ani instalować.

## Pierwszy efekt

Zapisz ten tekst jako `fala.txt`.

```text
name "Moja fala"

jasnosc = wave(x - time * 0.3)
color = color1 * jasnosc
```

1. Otwórz **Wspólne RGB → Efekty → Własny efekt**.
2. Kliknij **Dodaj z pliku** i wskaż `fala.txt`. Podgląd pojawi się od razu.
3. Kliknij **Włącz wspólne RGB** albo **Zastosuj**, żeby efekt trafił na urządzenia.

Zostaw okno otwarte i zmień coś w pliku, na przykład `0.3` na `1`. Po zapisaniu podgląd odświeży się sam. Na urządzenia nowa wersja trafia dopiero po kliknięciu **Zastosuj**.

Przycisk **Dodaj przykłady** instaluje sześć gotowych efektów z folderu [examples](examples). Każdy ma komentarze i możesz go dowolnie przerabiać.

| Przykład | Co pokazuje |
|---|---|
| [aurora.txt](examples/aurora.txt) | szum, `repeat`, przejścia między dwoma kolorami |
| [embers.txt](examples/embers.txt) | własne kolory `#rrggbb`, przełącznik, losowe iskry |
| [equalizer.txt](examples/equalizer.txt) | głośność dźwięku, słupki, `if` |
| [fireworks.txt](examples/fireworks.txt) | naciśnięcia klawiszy i myszy, zestaw kolorów |
| [lighthouse.txt](examples/lighthouse.txt) | kąty, kierunek i rozmiar z ustawień efektu |
| [rain.txt](examples/rain.txt) | kolumny, losowanie, ruch w dół |

## Zasady zapisu

- Jeden wiersz to jedno polecenie. Długi wzór możesz przenieść do następnego wiersza wewnątrz nawiasów albo po znaku działania.
- `//` zaczyna komentarz.
- `nazwa = wzór` zapamiętuje wynik. Nazwa może zawierać polskie litery. Późniejsze przypisanie zastępuje poprzednie.
- Wynik efektu to `color`. Musi być kolorem.
- `alpha` jest opcjonalna. 1 oznacza pełny kolor, 0 odsłania tło ustawione w zakładce **Tło**.
- Ułamki zapisuj z kropką: `0.5`.

Działania: `+ - * / %`, porównania `< > <= >= == !=` oraz `and`, `or`, `not`. Porównanie daje 1 (prawda) albo 0 (fałsz), więc możesz przez nie mnożyć. Kolory też można dodawać, mnożyć przez siebie i przez liczby.

## Co wie skrypt

| Nazwa | Znaczenie |
|---|---|
| `x`, `y` | miejsce na biurku od 0 do 1, od lewej do prawej i od góry do dołu |
| `aspect` | proporcja szerokości mapy do wysokości, ok. 1.78 |
| `time` | czas w sekundach, już przeliczony przez suwak **Tempo**. Co godzinę zaczyna od zera |
| `color1`, `color2` | dwa kolory użytkownika |
| `size` | suwak **Wielkość wzoru** od 0 do 1 |
| `along` | położenie od 0 do 1 wzdłuż kierunku wybranego przez użytkownika, z uwzględnieniem odwrócenia |
| `direction` | 1, a po odwróceniu kierunku −1 |
| `audio` | głośność wybranego źródła od 0 do 1 |
| `black`, `white`, `pi`, `tau` | stałe, `tau` to 2 × `pi` |

NGineHub pokazuje tylko te ustawienia, których skrypt używa. Zestaw kolorów pojawia się po użyciu `palette`.

## Funkcje

| Funkcja | Wynik |
|---|---|
| `rgb(r, g, b)` | kolor ze składowych od 0 do 1 |
| `hsv(barwa, nasycenie, jasność)` | kolor, barwa 0–1 obiega całą tęczę |
| `#ff8800` | kolor zapisany szesnastkowo |
| `palette(t)` | kolor z zestawu użytkownika, 0–1 obiega zestaw i wraca do początku |
| `mix(a, b, t)` | przejście od `a` do `b`, `t` jest przycinane do 0–1. Działa też na kolorach |
| `if(warunek, a, b)` | `a`, gdy warunek jest spełniony, w innym razie `b`. Jak JEŻELI w Excelu |
| `clamp(v)`, `clamp(v, a, b)` | przycięcie do 0–1 albo do zakresu |
| `min(a, b)`, `max(a, b)`, `abs(v)` | mniejsza, większa, wartość bez znaku |
| `wave(t)` | łagodna fala 0 → 1 → 0, powtarza się co 1 |
| `triangle(t)` | to samo z prostymi zboczami |
| `sin(v)`, `cos(v)` | sinus i cosinus, kąt w radianach |
| `floor(v)`, `fract(v)` | część całkowita i ułamkowa |
| `sqrt(v)`, `pow(a, b)`, `exp(v)` | pierwiastek, potęga, funkcja wykładnicza |
| `step(próg, v)` | 0 poniżej progu, 1 od progu |
| `smoothstep(a, b, v)` | łagodne przejście od 0 do 1 między `a` i `b` |
| `distance(x1, y1, x2, y2)` | odległość na mapie. 1 to wysokość mapy, więc koła są okrągłe |
| `length(a, b)` | długość odcinka o bokach `a` i `b` |
| `angle(dx, dy)` | kierunek od 0 do 1. 0 to w prawo, 0.25 w dół |
| `random(a)`, `random(a, b)` | stała losowa liczba 0–1 dla danej liczby całkowitej |
| `noise(a)`, `noise(a, b)`, `noise(a, b, c)` | gładki szum 0–1. Trzecia wartość dobrze nadaje się na czas |

`random` i `noise` dla tych samych wartości zawsze dają ten sam wynik. Dzięki temu każde urządzenie widzi ten sam obraz.

## Powtórzenia

`repeat` wykonuje fragment ustaloną liczbę razy, od 1 do 32. Licznik zaczyna od 0.

```text
name "Kropki"

color = black
repeat i 5 {
  srodek = 0.1 + i * 0.2
  kropka = clamp(1 - distance(x, y, srodek, wave(time * 0.2 + i * 0.1)) * 6)
  color = color + palette(i / 5) * kropka
}
```

## Klawisze i mysz

`each press` wykonuje fragment dla każdego z 12 najnowszych naciśnięć. Naciśnięcie znika po 2,8 sekundy.

```text
name "Kręgi"

color = color2 * 0.1
each press {
  promien = press.age * 0.8
  krawedz = clamp(1 - abs(distance(x, y, press.x, press.y) - promien) * 10)
  color = max(color, color1 * krawedz * clamp(1 - press.age / 2))
}
```

`press.x` i `press.y` to miejsce na mapie, a `press.age` to wiek w sekundach. Skrypt nie dowiaduje się, który klawisz naciśnięto, i niczego nie może nigdzie wysłać.

Nazwa użyta po raz pierwszy wewnątrz `{ }` działa tylko tam. Aby zebrać wynik z kilku obiegów, nadaj jej wartość przed nawiasem, tak jak `color` powyżej.

## Własne suwaki i przełączniki

```text
slider bars "Słupki" = 16 from 4 to 32
toggle mirror "Odbicie" = off

color = palette(floor(x * floor(bars)) / bars) * if(mirror, 1 - y, y)
```

Skrypt może mieć łącznie 4 suwaki i przełączniki. Suwak daje liczbę z podanego zakresu, przełącznik 1 albo 0. Dodatkowych wyborów koloru nie ma, do tego służą `color1` i `color2`.

Nazwę efektu i podpisy możesz podać w czterech językach w kolejności polski, angielski, niemiecki, francuski: `"Słupki|Bars|Balken|Barres"`. Brakujące tłumaczenie zastępuje pierwszy napis.

## Sprawdzenie bez urządzeń

Podgląd w NGineHub nie wymaga sprzętu. Skrypt możesz też sprawdzić w PowerShellu, bez otwierania okna programu.

```powershell
Start-Process -Wait -NoNewWindow .\nginehub.exe '--check-effect', 'fala.txt'
```

Polecenie wypisuje błąd z numerem wiersza albo nazwę efektu, koszt i jedną klatkę w kolorze. Do skryptów i testów automatycznych użyj kodu wyjścia: 0 oznacza poprawny plik.

```powershell
(Start-Process -Wait -PassThru -NoNewWindow .\nginehub.exe '--check-effect', 'fala.txt').ExitCode
```

## Ograniczenia

- Plik to tekst UTF-8 do 16 KB.
- Obraz ma 64 × 36 punktów i do 30 klatek na sekundę. Kolory między punktami są płynnie łączone.
- NGineHub liczy koszt skryptu przed uruchomieniem. Zbyt ciężki efekt dostaje komunikat zamiast spowalniać światła. Najwięcej kosztują `palette`, `noise` z trzema wartościami, `hsv`, `noise` i `pow`, a wszystko wewnątrz `each press` liczy się dwunastokrotnie.
- Skrypt nie ma dostępu do plików, sieci, zegara, nazw klawiszy ani pamięci poprzedniej klatki. Dla tych samych danych zawsze daje ten sam obraz.
- Dzielenie przez zero i podobne działania nie psują efektu. `1 / 0` daje bardzo dużą liczbę, a `0 / 0` zero.
- Gdy zastosowanego skryptu nie da się wczytać, urządzenia świecą pierwszym kolorem z ustawień.

Zainstalowane efekty leżą w `%LOCALAPPDATA%\NGineHub\effects`. Możesz tam kopiować pliki `.txt` ręcznie.

## Licencja

SDK i przykłady są dostępne na [licencji MIT](LICENSE). Twoje własne skrypty należą do Ciebie.
