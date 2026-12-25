# NGineHub OLED SDK

Wyświetl na chwilę wynik meczu, postęp kompilacji albo własny rysunek. Aplikacja przekazuje treść lokalnemu silnikowi SteelNgine. Silnik obsługuje urządzenie i wraca do zwykłego widoku po upływie ustawionego czasu.

Wystarczy CPython 3.11 lub nowszy. Klient korzysta z wbudowanego modułu Windows `_winapi`. Rysowanie i testy offline działają też poza Windows. Nie trzeba instalować pakietów przez pip.

## Podgląd bez sprzętu

Rozpakuj archiwum i otwórz terminal w katalogu z plikiem `demo.py`. W repozytorium jest to `sdk/oled`.

```powershell
python demo.py --progress 75
python demo.py --text "Kompilacja gotowa"
```

Bez `--screen` przykład pokazuje pasek albo tekst w terminalu. Na urządzeniu czcionkę i przewijanie dobiera SteelNgine.

## Pierwszy napis na urządzeniu

1. W panelu OLED wybierz urządzenie i włącz **Steruj ekranem**.
2. W sekcji **Pokaż na chwilę** włącz **Treści aplikacji (OLED SDK)**. Udostępnij osobno każdy ekran, z którego mają korzystać aplikacje lokalne.
3. Uruchom `python demo.py --list`. Polecenie podaje identyfikatory, rozmiary i nazwy udostępnionych ekranów.
4. Użyj identyfikatora z listy. Przykładowo `keyboard` oznacza ekran klawiatury, a `station` ekran stacji.

```powershell
python demo.py --screen keyboard --text "Zostały 3 okrążenia" --ttl-ms 5000
python demo.py --screen station --progress 75 --ttl-ms 3000
python demo.py --screen station --clear
```

Każdy ekran przechowuje tylko ostatnią treść SDK. Kolejne żądanie innej aplikacji może ją zastąpić. Polecenie `clear` usuwa bieżącą treść SDK wybranego ekranu. GameSense, aktywne powiadomienia i wygaszacz mają pierwszeństwo. Negatyw i ochrona OLED działają również na obrazach SDK.

## Własny skrypt

Skopiuj [oled.py](oled.py) obok swojego pliku. `screens()` zwraca listę obiektów `Screen` z polami `id`, `name`, `width` i `height`. Do metod `text`, `frame` i `clear` możesz przekazać obiekt ekranu albo jego identyfikator.

```python
from oled import OLED, OLEDError

client = OLED()
try:
    client.text("keyboard", "Pobieranie\n75%", ttl_ms=3000)
except OLEDError as error:
    print("Błąd OLED", error.code)
```

Przekaż od jednego do czterech wierszy rozdzielonych znakiem LF (`\n`). Tekst może mieć łącznie do 256 znaków Unicode. Same białe znaki, tabulatory i CR są niedozwolone. Czas widoczności wynosi domyślnie 2000 ms. Możesz go ustawić od 100 do 30 000 ms.

### Obraz jednego bitu na piksel

Poniższy skrypt rysuje ramkę, przekątną i kwadrat. Wymiary pobiera z wybranego ekranu.

```python
from oled import OLED

client = OLED()
screen = next((s for s in client.screens() if s.id == "station"), None)
if screen is None:
    raise SystemExit("Udostępnij ekran stacji w panelu OLED.")

image = screen.canvas()
image.rect(0, 0, image.width, image.height)
image.line(1, image.height - 2, image.width - 2, 1)
image.rect(5, 5, 10, 10, fill=True)
image.pixel(8, 8, on=False)
client.frame(screen, image, ttl_ms=4000)
```

Punkt `(0, 0)` leży w lewym górnym rogu. X rośnie w prawo, Y w dół. `line` przyjmuje współrzędne obu końców. `rect` przyjmuje początek, szerokość i wysokość. Parametr `on=False` gasi piksele. Aby testować bez urządzenia, utwórz `Canvas(128, 40)` i wywołaj `print(image.preview())`.

## Obsługa błędów

Wywołania są synchroniczne. W aplikacji z interfejsem użyj wątku roboczego i wysyłaj tylko najnowszą klatkę. Klient wyznacza wspólny limit dwóch sekund na wymianę i anuluje oczekującą operację po przekroczeniu czasu. Błędne argumenty wykryte lokalnie powodują `ValueError` lub `TypeError`.

| `OLEDError.code` | Co sprawdzić |
|---|---|
| `unavailable` | Czy działa SteelNgine i czy co najmniej jeden ekran ma włączoną obsługę SDK. |
| `unknown_screen` | Ponownie pobierz listę ekranów po zmianie urządzenia lub uprawnień. |
| `timeout` | Spróbuj ponownie po krótkiej przerwie. |
| `invalid_frame`, `invalid_text`, `invalid_ttl` | Sprawdź wymiary, znaki tekstu i czas widoczności. |
| `invalid_request`, `line_too_long`, `invalid_reply` | Sprawdź format JSON, limit długości i wersję protokołu. |

## Protokół v1 dla innych języków

Każde żądanie otwiera nowy lokalny potok nazwany Windows `\\.\pipe\nginehub-oled-v1-steelngine`. Wyślij jeden obiekt JSON w UTF-8 zakończony LF. Limit wynosi 16 384 bajty bez LF. Odczytaj jedną odpowiedź zakończoną LF, odeślij pustą linię (jeden bajt `0A`) również po odpowiedzi z błędem i zamknij uchwyt.

```json
{"op":"list"}
```

Przykładowa odpowiedź na listę ekranów wygląda następująco.

```json
{"version":1,"ok":true,"screens":[{"id":"keyboard","name":"SteelSeries Apex","width":128,"height":40}],"error":null}
```

Pozostałe operacje zwracają pustą tablicę `screens`. Przy błędzie `ok` ma wartość `false`, a `error` zawiera kod. Każdy z poniższych wierszy wymaga własnego połączenia.

```json
{"op":"text","screen":"keyboard","text":"Etap 1\nGotowe","ttl_ms":2000}
{"op":"clear","screen":"keyboard"}
```

Żądanie `frame` zamiast pola `text` zawiera pole `hex` z obrazem zapisanym szesnastkowo. Wiersze biegną od góry, najbardziej znaczący bit oznacza lewy piksel. Każdy wiersz zajmuje `(width + 7) // 8` bajtów. Niewykorzystane bity na końcu wiersza muszą być zerami. Biały piksel w pierwszej i dziewiątej kolumnie wiersza o szerokości 9 pikseli daje `8080`.

## Testy i licencja

`python -B -m unittest -v test_oled` uruchamia testy bez huba i sprzętu. Osobny skrypt `python -B test_pipe.py demo` wymaga uruchomionego serwera testowego z projektu NGineHub i akceptuje tylko dostawcę `demo`.

Kod SDK i przykładów jest dostępny na licencji MIT. Dołącz treść licencji z informacją o prawach autorskich przy rozpowszechnianiu kopii. W repozytorium licencję znajdziesz w `sdk/LICENSE`, a w archiwum obok skryptów.
