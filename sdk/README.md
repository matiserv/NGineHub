# SDK zewnętrznych integracji NGineHub

Integrację możesz napisać w **dowolnym języku**. Dostarcz program Windows o nazwie `provider.exe`, który odczytuje JSON ze standardowego wejścia i odpowiada na standardowym wyjściu. Hub rysuje kontrolki, obsługuje wspólne RGB i kieruje polecenia do właściwego egzemplarza. Twój program wykrywa urządzenia, odczytuje ich stan i wykonuje zmiany.

Są dwie wersje. **V1** ma wspólne RGB i proste kontrolki: przełącznik, suwak, przycisk i tekst. **V2** dodaje [ustawienia, baterię, profile i własny rysunek](#wersja-2-pełna-strona-urządzenia), a urządzenie dostaje taką samą stronę jak w markach wbudowanych. Paczki v1 działają bez zmian.

Jeśli Twój sprzęt mówi protokołem, który hub już zna, albo chcesz tylko podmienić rysunek, [nie potrzebujesz programu](#paczka-bez-programu).

## Licencja

To SDK wraz z przykładem Sample Light jest dostępne na [licencji MIT](LICENSE). Możesz użyć przykładu we własnym projekcie, również komercyjnym. Przy rozpowszechnianiu jego kopii lub istotnej części dołącz treść licencji z notą praw autorskich.

## Uruchom przykład bez huba

Są dwa przykłady: [Sample Light](sample-light/Provider.cs) dla v1 i [Sample Mouse](sample-mouse/Provider.cs) dla v2.

[Sample Light](sample-light/Provider.cs) symuluje podkładkę z ośmioma diodami. Nie otwiera żadnych urządzeń. Wymaga kompilatora `csc.exe` z .NET Framework 4 i biblioteki systemowej `System.Web.Extensions`. Skrypty nie pobierają zależności.

Rozpakuj `NGineHub-Integration-SDK.zip` do pustego katalogu. Otwórz PowerShell w katalogu, w którym widzisz folder `sdk`. Jeśli korzystasz z repozytorium, zacznij w jego katalogu głównym. Uruchom testy poleceniem

```powershell
.\sdk\test.ps1
```

[Test](test.ps1) kompiluje przykład, uruchamia go w katalogu paczki i udaje huba. Sprawdza skan, cztery języki, zmianę ustawień, błędne żądania, ostatnią klatkę RGB, przywrócenie ustawień i zakończenie procesu. Sama kompilacja obu przykładów to `.\sdk\build.ps1`. Skrypty zapisują wynik w `target\sdk\`. Żaden nie instaluje integracji.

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
2. Utwórz katalog o tej samej nazwie. Umieść w nim [integration.json](sample-light/integration.json) w UTF-8 z dokładnie czterema polami (w v2 także `artwork`) oraz własny `provider.exe`. Przy językach interpretowanych dostarcz program uruchamialny Windows z potrzebnym środowiskiem. Hub uruchamia bezpośrednio EXE **bez argumentów**, z katalogiem paczki jako katalogiem roboczym.
3. Skopiuj katalog do `%LOCALAPPDATA%\NGineHub\integrations\`. Hub rozpoznaje do 32 paczek. Manifest może zajmować do 64 KiB, a EXE do 128 MiB. Użyj zwykłych plików i katalogów bez dowiązań.
4. Odśwież huba i włącz paczkę w **Integracjach zewnętrznych**. Zatwierdzaj wyłącznie programy, którym ufasz. Po zmianie EXE lub manifestu hub wymaga ponownego włączenia. Przed aktualizacją albo usunięciem paczki wyłącz ją w hubie.

Program działa z uprawnieniami użytkownika, w tym dostępem do plików i sieci. Job Object służy do zakończenia procesu i jego pomocników razem z hubem. Nie ogranicza ich dostępu do systemu. Zgoda obejmuje skrót manifestu, głównego EXE i rysunków. Samodzielnie zweryfikuj dodatkowe biblioteki i pozostałe pliki od dostawcy.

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

## Wersja 2: pełna strona urządzenia

Wpisz w manifeście `"api":2`. Hub wyśle wtedy `{"op":"scan","api":2,…}`, a polecenia `set` i `rgb` działają tak samo jak w v1. Kompletny przykład to [Sample Mouse](sample-mouse/Provider.cs).

### Dodatkowe pola w `scan`

```json
{"id":"mouse1","kind":"mouse","name":"Example Mouse","leds":2,
 "lights":[{"x":0.5,"y":0.22,"zone":"wheel"},{"x":0.5,"y":0.76,"zone":"logo"}],
 "settings":true,"battery":true,"note":"Połączenie radiowe"}
```

| Pole | Znaczenie |
|---|---|
| `lights` | Miejsce każdej diody w kolejności z `rgb`. `x` i `y` od 0 do 1, `y` rośnie w dół. Opcjonalnie `zone` (`logo`, `wheel`, `top`, `middle`, `bottom`, `left`, `right`, `extra:1`…) i `key`, czyli kod HID klawisza nad diodą. Bez tej listy diody stoją w jednej linii. |
| `board` | Klawiatura: `{"columns":18.25,"first_row":0}`. Szerokość w zwykłych klawiszach. `first_row` to 1, gdy brakuje rzędu F. |
| `single_colour` | Diody mają jedną barwę, więc hub ukrywa wybór kolorów. |
| `still` | Każda klatka zapisuje się w trwałej pamięci urządzenia. Hub proponuje wtedy tylko efekty bez ruchu. |
| `settings` | Urządzenie odpowiada na `read` i `write`. |
| `battery` | Urządzenie odpowiada na `battery`. Hub pokazuje poziom na pasku okna, w zasobniku i w powiadomieniach. |
| `note` | Krótka uwaga pod nazwą. |

Kontrolki z v1 (`controls`) trafiają na zakładkę **Ustawienia producenta**. Używaj ich tylko do rzeczy, których nie ma w tabeli ustawień poniżej.

### `read`: ustawienia

```json
{"op":"read","device":"mouse1"}
```

```json
{"ok":true,"storage":"device","origin":"device",
 "battery":{"percent":72,"charging":false},
 "profiles":{"active":1,"count":2},"factory_reset":true,
 "lists":{"actions":[{"value":4,"label":"Wstecz"},{"value":5,"label":"Dalej"}]},
 "settings":[
  {"setting":"dpi_stage:1","type":"range","value":800,"min":100,"max":26000,"step":100,"unit":"dpi"},
  {"setting":"polling_rate","type":"choice","value":1000,"options":[{"value":500,"label":"500 Hz"},{"value":1000,"label":"1000 Hz"}]},
  {"setting":"button:forward","type":"choice","value":5,"options":"actions"},
  {"setting":"angle_snapping","type":"toggle","value":false},
  {"setting":"zone_colour:logo","type":"colour","value":[0,120,255]}]}
```

Podajesz wartości i zakresy. Nazwy, kolejność, karty i tłumaczenia ustawień dokłada hub. Wymagane jest tylko `settings`, reszta pól jest opcjonalna.

- `storage`: `device`, gdy zapis zostaje w urządzeniu, albo `until_reconnected`.
- `origin`: `device`, gdy wartości pochodzą z urządzenia, `remembered`, gdy z pamięci twojego programu, `assumed`, gdy są domyślne.
- `notice` to uboczny skutek zapisu, a `model` nazwa modelu znana dopiero po odczycie.
- `lists` to listy wyboru wspólne dla wielu ustawień. Dzięki nim klawiatura ze 100 klawiszami mieści się w limicie 64 KiB.
- Jednostki `unit`: `level`, `dpi`, `percent`, `milliseconds`, `seconds_or_off`, `minutes_or_off`, `half_decibels` (z polem `zero`, czyli krokiem oznaczającym 0 dB) i `hundredths_of_millimetre`.
- Limity: 256 ustawień i 512 pozycji listy. Jeden błędny wpis odrzuca całą odpowiedź, bo połowa ustawień wyglądałaby jak ich brak.

| Karta | Nazwy ustawień |
|---|---|
| Czułość | `active_dpi_stage`, `dpi_stage_count`, `dpi_stage:N`, `dpi_stage_vertical:N`, `dpi_stage_colour:N`, `lift_off`, `angle_snapping` |
| Reakcja | `polling_rate`, `debounce`, `actuation_point`, `rapid_trigger`, `rapid_trigger_press`, `rapid_trigger_release`, `top_dead_zone`, `bottom_dead_zone`, `stability_mode`, `auto_calibration` |
| Podświetlenie | `effect`, `brightness`, `idle_brightness`, `speed`, `direction`, `random_colour`, `colour:N`, `zone_colour:STREFA`, `reactive_colour`, `power_on_effect` |
| Tryb gry | `game_mode`, `lock_windows_key`, `lock_alt_tab`, `lock_alt_f4`, `snap_tap:left_right`, `snap_tap:forward_back` |
| Klawisze | `key:KOD_HID`, `fn_key:KOD_HID` |
| Przyciski | `button:PRZYCISK`, `button_modifiers:PRZYCISK`, `wheel_mode`, `wheel_acceleration`, `smart_wheel` |
| Dźwięk | `volume`, `high_gain`, `sidetone`, `noise_cancelling`, `noise_cancelling_level`, `ambient_volume`, `volume_limiter`, `surround`, `game_chat_balance`, `microphone_volume`, `microphone_mute`, `polar_pattern`, `high_pass_filter`, `microphone_noise_reduction`, `microphone_gate`, `microphone_levelling`, `line_output`, `stream_level:computer`, `stream_level:line_input`, `stream_level:microphone`, `bluetooth_at_start`, `bluetooth_calls`, `voice_prompts`, `wear_detection` |
| Korektor | `equaliser_preset`, `equaliser_band:HERCE` |
| Ekran | `screen_brightness`, `screen_timeout` |
| Zasilanie | `microphone_light`, `transmitter_light`, `radio_mode`, `lighting_timeout`, `sleep_time`, `low_battery_warning` |

`PRZYCISK` to `left`, `right`, `middle`, `back`, `forward`, `dpi`, `wheel_up`, `wheel_down`, `tilt_left`, `tilt_right`, `sniper`, `side:PŁYTKA:NUMER` albo `extra:N`.

### `write`, `battery`, `profile`, `factory`

```json
{"op":"write","device":"mouse1","changes":[{"setting":"dpi_stage:1","value":1600}]}
{"op":"battery","device":"mouse1"}
{"op":"profile","device":"mouse1","number":2}
{"op":"factory","device":"mouse1"}
```

`changes` zawiera tylko to, co użytkownik zmienił. Na `write`, `profile` i `factory` odpowiedz tak jak na `read`, wartościami **odczytanymi po zapisie**. Hub porówna je z prośbą i powie użytkownikowi, jeśli urządzenie ich nie przyjęło. Na `battery` odpowiedz `{"ok":true,"battery":{"percent":72,"charging":false}}`, a na kablu `{"ok":true,"battery":null}`. Pomiń `charging`, jeśli urządzenie go nie podaje. Hub pyta o baterię mniej więcej co minutę.

Na te cztery polecenia i `read` masz **10 sekund**. W tym czasie hub nie wysyła klatek RGB do twojego programu.

Przy błędzie odeślij `{"ok":false,"error":"asleep"}`. Hub zna kody `asleep` (uśpione), `unavailable`, `not_confirmed`, `changed_meanwhile`, `empty_profile`, `other_model`, `not_paired` i `unexpected_reply`. Inne teksty pokazuje jako brak połączenia.

### Własny rysunek

Dołóż plik SVG lub PNG do katalogu paczki i opisz go w [manifeście](sample-mouse/integration.json) w polu `artwork`. `models` to nazwy modeli, `width` i `height` proporcje obrazu, a `buttons`, `zones` i `parts` to miejsca na nim. Pole `side` mówi, po której stronie stoi podpis: `left`, `right` albo `inside` (wprost na rysunku). Części słuchawek i mikrofonów to `headband`, `left_cup`, `right_cup`, `microphone`, `mute`, `gain` i `pattern`. Klawiatura podaje `keys` z polami `x`, `y`, `width` i `columns`, a kapturki rysuje hub.

Limit to 16 rysunków po 512 KiB, PNG do 4096 × 4096. Nazwa pliku ma ten sam wzorzec co identyfikator. SVG musi mieć `viewBox` i nie może odwoływać się do innych plików ani do sieci.

## Paczka bez programu

Wiele klawiatur i myszy różnych marek ma tę samą elektronikę. Wystarczy wtedy opis w `integration.json` z `"api": 2`, bez `provider.exe`. Z urządzeniem rozmawia hub, więc strona, zapis i bateria działają tak jak w markach wbudowanych. Paczka nie może wysłać własnych bajtów. Zgoda użytkownika nadal jest potrzebna i obejmuje opis oraz rysunki.

Gotowy przykład to [Sample Device](sample-device/integration.json).

```json
{
  "api": 2, "id": "moja-klawiatura", "name": "Moja klawiatura", "vendor": "Ja",
  "hardware": [{
    "name": "Marka Model 65",
    "usb": [
      { "vid": "0c45", "pid": "80af", "names": ["Nazwa z Windows"] },
      { "vid": "0c45", "pid": "fefe", "names": ["Nazwa odbiornika"], "receiver": true }
    ],
    "protocol": { "type": "sonix", "layout": "65-iso", "magnetic": 3.2 }
  }]
}
```

- `usb` ma do 16 numerów jednego modelu, zapisanych czterema cyframi szesnastkowymi. `names` to dokładne nazwy produktu USB. Podaj je, gdy numer dzieli wiele marek.
- `receiver` oznacza odbiornik. Gdy kabel i odbiornik są podłączone razem, hub pokazuje jedno urządzenie.
- Jeśli tę samą sztukę zna wbudowana marka, zostaje jej wpis.
- Paczka mieści 64 modele.

| `type` | Pola | Skąd je wziąć |
|---|---|---|
| `sonix` | `layout`: `65`, `65-iso`, `65-home`, `65-home-iso`, `75`, `75-iso`, `81`, `85`, `tkl`, `tkl-iso`, `full`, `full-iso`. Opcjonalnie `magnetic` (skok w mm, 1–4), `white_only`, `light_levels` (1–10, zwykle 5) i `key_delay`. `names` jest wymagane | konfigurator WWW producenta |
| `compx` | `cid`, `mids`, `transport` (`feature` albo `output`), `highest_dpi`, `dpi_stages` (1–8), `highest_rate` (1000, 2000, 4000, 8000). Opcjonalnie `main_lighting` i `buttons`, np. `{"left": 0, "right": 1}` | [opis protokołu](../docs/protocols/compx.md) |
| `recognised` | `kind`, np. `keyboard` | urządzenie bez znanego protokołu: sama nazwa i rysunek |

Mysz `compx` podaje własne `cid` i `mids`. Przy innych numerach hub niczego nie zapisuje. Klawiatura VIA albo Vial nie potrzebuje opisu, bo hub rozpoznaje ją sam.

**Tylko rysunki.** Pomiń `hardware` i podaj samo `artwork`. Taki rysunek zastąpi wygląd każdego modelu o pasującej nazwie, także z marki wbudowanej. Pola opisuje [Własny rysunek](#własny-rysunek).
