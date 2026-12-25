# SDK zewnętrznych integracji NGineHub v1

Integrację możesz napisać w **dowolnym języku**. Dostarcz program Windows o nazwie `provider.exe`, który odczytuje JSON ze standardowego wejścia i odpowiada na standardowym wyjściu. Hub rysuje kontrolki, obsługuje wspólne RGB i kieruje polecenia do właściwego egzemplarza. Twój program wykrywa urządzenia, odczytuje ich stan i wykonuje zmiany.

## Licencja

To SDK wraz z przykładem Sample Light jest dostępne na [licencji MIT](LICENSE). Możesz użyć przykładu we własnym projekcie, również komercyjnym. Przy rozpowszechnianiu jego kopii lub istotnej części dołącz treść licencji z notą praw autorskich.

## Uruchom przykład bez huba

[Sample Light](sample-light/Provider.cs) symuluje podkładkę z ośmioma diodami. Nie otwiera żadnych urządzeń. Wymaga kompilatora `csc.exe` z .NET Framework 4 i biblioteki systemowej `System.Web.Extensions`. Skrypty nie pobierają zależności.

Rozpakuj `NGineHub-Integration-SDK.zip` do pustego katalogu. Otwórz PowerShell w katalogu, w którym widzisz folder `sdk`. Jeśli korzystasz z repozytorium, zacznij w jego katalogu głównym. Uruchom testy poleceniem

```powershell
.\sdk\test.ps1
```

[Test](test.ps1) kompiluje przykład, uruchamia go w katalogu paczki i udaje huba. Sprawdza skan, cztery języki, zmianę ustawień, błędne żądania, ostatnią klatkę RGB, przywrócenie ustawień i zakończenie procesu. Sama kompilacja to `.\sdk\build.ps1`. Oba skrypty zapisują wynik w `target\sdk\sample-light\`. Żaden nie instaluje integracji.

Możesz też wysłać własne polecenia do jednej instancji procesu.

```powershell
$scan = '{"op":"scan","api":1,"language":"pl"}'
@(
    $scan
    '{"op":"set","device":"pad1","control":"brightness","value":35}'
    '{"op":"rgb","device":"pad1","colors":[[255,0,0],[255,80,0],[255,210,0],[0,255,0],[0,255,255],[0,0,255],[90,0,255],[255,0,180]]}'
    $scan
    '{"op":"rgb","device":"pad1","colors":[]}'
    $scan
) | & .\target\sdk\sample-light\provider.exe
```

W drugim skanie pole **Stan** pokazuje osiem kolorów w zapisie `#RRGGBB`. Po pustej klatce wraca **Online**, a **Jasność** pozostaje na poziomie 35. Przycisk **Test** zwiększa licznik w polu **Stan**. Przykład pamięta ustawienia tylko przez czas życia procesu.

## Przygotuj i zainstaluj paczkę

1. Wybierz stabilny identyfikator paczki, np. `sample-light`. Każdy identyfikator w API ma od 1 do 48 znaków, zaczyna się małą literą ASCII i zawiera tylko `a-z`, `0-9` oraz `-`. Wzorzec to `^[a-z][a-z0-9-]{0,47}$`.
2. Utwórz katalog o tej samej nazwie. Umieść w nim [integration.json](sample-light/integration.json) w UTF-8 z dokładnie czterema polami oraz własny `provider.exe`. Przy językach interpretowanych dostarcz program uruchamialny Windows z potrzebnym środowiskiem. Hub uruchamia bezpośrednio EXE **bez argumentów**, z katalogiem paczki jako katalogiem roboczym.
3. Skopiuj katalog do `%LOCALAPPDATA%\NGineHub\integrations\`. Hub rozpoznaje do 32 paczek. Manifest może zajmować do 8 KiB, a EXE do 128 MiB. Użyj zwykłych plików i katalogów bez dowiązań.
4. Odśwież huba i włącz paczkę w **Integracjach zewnętrznych**. Zatwierdzaj wyłącznie programy, którym ufasz. Po zmianie EXE lub manifestu hub wymaga ponownego włączenia. Przed aktualizacją albo usunięciem paczki wyłącz ją w hubie.

Program działa z uprawnieniami użytkownika, w tym dostępem do plików i sieci. Job Object służy do zakończenia procesu i jego pomocników razem z hubem. Nie ogranicza ich dostępu do systemu. Zgoda obejmuje skrót manifestu i głównego EXE. Samodzielnie zweryfikuj dodatkowe biblioteki i pozostałe pliki od dostawcy.

Manifest przykładu

```json
{"api":1,"id":"sample-light","name":"Sample Light","vendor":"Example"}
```

Pierwszą instalację przykładu po kompilacji wykonasz w tym samym oknie PowerShella.

```powershell
$root = Join-Path $env:LOCALAPPDATA 'NGineHub\integrations'
$dest = Join-Path $root 'sample-light'
if (Test-Path -LiteralPath $dest) { throw 'Paczka sample-light już istnieje' }
New-Item -ItemType Directory -Path $dest | Out-Null
Copy-Item -LiteralPath '.\target\sdk\sample-light\integration.json', '.\target\sdk\sample-light\provider.exe', '.\target\sdk\sample-light\LICENSE' -Destination $dest
```

## Protokół NDJSON

Jeden proces obsługuje wiele żądań. Czytaj z `stdin` do LF, przetwórz żądanie, zapisz dokładnie jeden obiekt JSON w jednym wierszu `stdout`, zakończ LF i opróżnij bufor. Kodowanie to UTF-8 bez BOM. Każdy obiekt może mieć do **65 536 bajtów** włącznie, bez zakończenia wiersza. Limit **2 sekund** obejmuje wysłanie żądania i otrzymanie odpowiedzi. Po EOF zakończ proces.

Nie wysyłaj spontanicznych powiadomień, logów ani pustych wierszy na `stdout`. W trybie uruchomionym przez hub `stderr` jest pomijany. Po błędzie transportu hub może zamknąć proces. Przy błędzie konkretnego polecenia odeślij np. `{"ok":false,"error":"Nie znaleziono urządzenia"}` i zaczekaj na następny wiersz.

### `scan` — wykrywanie, język i ustawienia

Żądanie

```json
{"op":"scan","api":1,"language":"pl"}
```

Odpowiedź

```json
{"ok":true,"devices":[{"id":"pad1","kind":"mousepad","name":"Example Pad","leds":8,"controls":[{"id":"power","label":"Zasilanie","type":"toggle","value":true},{"id":"brightness","label":"Jasność","type":"slider","min":0,"max":100,"value":75},{"id":"test","label":"Test","type":"button"},{"id":"state","label":"Stan","type":"text","value":"Online"}]}]}
```

- Zwracaj do 32 podłączonych urządzeń. Przy braku sprzętu odpowiedz `{"ok":true,"devices":[]}`.
- `device.id` identyfikuje konkretny egzemplarz w paczce. Dla dwóch identycznych myszy zachowaj osobne, stabilne identyfikatory, np. przypisane do numerów seryjnych. Kolejność wykrycia może zmienić się po restarcie.
- Rodzaje `kind` to `keyboard`, `mouse`, `mousepad`, `headset`, `microphone`, `motherboard`, `gpu`, `wheel`, `speakers` i `strip` (pasek LED).
- `leds` oznacza liczbę niezależnych punktów RGB od 0 do 512. Wartość 0 wyłącza przesyłanie klatek dla tego urządzenia.
- Na urządzenie przypada do 32 kontrolek. Każda ma unikatowy w urządzeniu `id`. Tłumacz `label` i teksty stanu według `language` (`pl`, `en`, `de`, `fr`). Zachowaj te same identyfikatory po zmianie języka. Nazwy, etykiety i wartości tekstowe mają być niepuste, bez znaków sterujących, do 180 bajtów UTF-8.

### `set` — zmiana ustawienia

```json
{"op":"set","device":"pad1","control":"power","value":false}
```

| Typ | Dane w `scan` | `value` w `set` |
|---|---|---|
| `toggle` | `value` jako wartość logiczna | `true` albo `false` |
| `slider` | liczby całkowite `min`, `max`, `value`, gdzie −100000 ≤ min < max ≤ 100000 | liczba całkowita od `min` do `max` włącznie |
| `button` | bez pola `value` | `null` |
| `text` | `value` jako tekst stanu | tylko odczyt |

Sprawdź urządzenie, kontrolkę i typ wartości przed zmianą. Po udanej operacji odpowiedz `{"ok":true}`. W kolejnym skanie zwróć aktualne ustawienia.

### `rgb` — wspólne podświetlenie

```json
{"op":"rgb","device":"pad1","colors":[[255,0,0],[255,80,0],[255,210,0],[0,255,0],[0,255,255],[0,0,255],[90,0,255],[255,0,180]]}
```

Klatka zawiera dokładnie `leds` trójek `[R,G,B]` w stałej kolejności. Kanały są liczbami całkowitymi od 0 do 255. Sprawdź całą klatkę przed wysłaniem danych do sprzętu. Zachowaj lokalne ustawienia niezależnie od kolejnych klatek.

```json
{"op":"rgb","device":"pad1","colors":[]}
```

Pusta tablica kończy synchronizację i przywraca lokalne sterowanie. Aby wygasić wszystkie diody w trakcie synchronizacji, wyślij pełną klatkę zer. Dla obu operacji potwierdź sukces odpowiedzią `{"ok":true}`.
