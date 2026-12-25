# ChatMix v1 dla skrótów i pokręteł

SDK ChatMix jest dostępne na licencji MIT. Obejmuje ona klientów Python i CLI, protokół, transport oraz tę dokumentację. Pełny tekst MIT znajdziesz na początku pliku `chatmix.py`. Obsługa miksera w silniku SteelNgine pozostaje na MPL-2.0.

W NGineHub wybierz **Audio → Moduł audio → Miks → Suwak** i przypisz programy do kanałów Gra i Czat. Na tym samym komputerze uruchom `ngine-chatmix.exe` z katalogu huba. Klient korzysta z już działającego silnika SteelNgine. Nie uruchamia silnika, nie włącza Audio i nie przełącza fizycznego pokrętła.

```powershell
.\ngine-chatmix.exe get
.\ngine-chatmix.exe set -25
.\ngine-chatmix.exe step 5
.\ngine-chatmix.exe center
```

Wartość `-100` oznacza pierwszeństwo gry, `0` pozostawia oba kanały bez dodatkowego tłumienia, a `100` daje pierwszeństwo rozmowie. `step` dodaje do bieżącego balansu liczbę całkowitą od −200 do 200 i zatrzymuje się na końcu skali. Dwa niezależne kontrolery mogą wysyłać kroki bez osobnego odczytu. Silnik wykonuje je po kolei.

Każda odpowiedź to jeden wiersz JSON. W trybie pojedynczego polecenia kod wyjścia `0` oznacza sukces, `1` błąd wykonania, a `2` złą składnię CLI.

```json
{"version":1,"ok":true,"state":{"audio_enabled":true,"source":"slider","balance":25,"game":75,"chat":100},"error":null}
```

`game` i `chat` to mnożniki procentowe przed zastosowaniem pozostałych ustawień głośności. Przy `source: "dial"` odczyt pokazuje stan pokrętła. Przy wyłączonym Audio mnożniki wynoszą 100, a w trybie suwaka `balance` wskazuje zapamiętane ustawienie. `get` odczytuje stan bez zmiany profilu.

## Enkoder i JSON Lines

Polecenie `ngine-chatmix.exe stream` obsługuje wiele zmian w jednym procesie. Wyślij po jednym wierszu UTF-8 z końcowym LF lub CRLF. Limit wynosi 512 bajtów bez LF. Na każdy wiersz dostaniesz jedną odpowiedź w tej samej kolejności, także po błędzie. Zamknięcie stdin kończy pracę. Nie ma samoczynnych powiadomień. Do odświeżenia wyświetlacza wystarczy `get` po połączeniu i sprawdzanie odpowiedzi po każdej zmianie.

```jsonl
{"op":"get"}
{"op":"step","delta":3}
{"op":"set","balance":-50}
{"op":"center"}
```

## Python 3

Pobierz [chatmix.py](../examples/chatmix.py) i umieść obok swojego skryptu. Moduł wymaga tylko biblioteki standardowej. Szuka `ngine-chatmix.exe` obok siebie, a następnie w `%LOCALAPPDATA%\NGineHub`. Możesz też wskazać plik przez `ChatMix(executable=r"D:\NGineHub\ngine-chatmix.exe")`.

Uruchom `python chatmix.py`, aby odczytać bieżący stan bez przesuwania suwaka. W swoim skrypcie otwórz jedną sesję na czas obsługi pokrętła. Poniższy przykład pozwala przetestować obrót i wciśnięcie z klawiatury.

```python
from chatmix import ChatMix, ChatMixError

try:
    with ChatMix() as mixer:
        print(mixer.get())
        while True:
            key = input("− Gra [-], Czat [+], środek [0], wyjście [Enter] ").strip()
            if not key:
                break
            if key == "0":
                state = mixer.center()
            elif key in ("-", "+"):
                state = mixer.step(5 if key == "+" else -5)
            else:
                continue
            print("Balans", state["balance"])
except ChatMixError as error:
    print("Błąd ChatMix", error.code, error.state)
```

`mixer.set(-25)` ustawia konkretny balans. Każda z czterech metod zwraca słownik `state`. Wywołania są synchroniczne, więc w aplikacji graficznej wykonuj je poza wątkiem interfejsu. Blok `with` sam wywołuje `mixer.close()`.

Nieprawidłowy typ liczby powoduje `TypeError`, przekroczenie zakresu powoduje `ValueError`, a problem z uruchomieniem programu powoduje `OSError`. Przy błędzie silnika `ChatMixError.code` zawiera kod z tabeli, a `ChatMixError.state` zawiera stan lub `None`. Moduł dodatkowo zgłasza `closed` po zamknięciu sesji, `disconnected` po utracie procesu i `invalid_reply` po nieprawidłowej odpowiedzi. W tych trzech przypadkach otwórz nową sesję i sprawdź stan przez `get()` przed kolejną zmianą.

| Kod błędu | Co zrobić |
|---|---|
| `audio_disabled` | Włącz moduł Audio w hubie. |
| `hardware_dial` | Wybierz **Suwak**, aby zezwolić na sterowanie z aplikacji. |
| `out_of_range` | Podaj balans od −100 do 100 albo krok od −200 do 200. |
| `invalid_request` | Sprawdź operację i jej pola. Wartości muszą być liczbami całkowitymi. |
| `line_too_long` | Skróć wiersz do 512 bajtów. |
| `unavailable` | Sprawdź, czy silnik działa w tej samej sesji Windows. |
| `timeout` | Odczytaj `get` przed kolejną zmianą. Po utracie odpowiedzi powtórzenie `step` mogłoby dodać krok drugi raz. |

Przy błędzie pole `state` może mieć wartość `null`. Klient dostaje wyłącznie bieżące parametry ChatMix. Ustawienia mikrofonu, listy aplikacji i inne dane profilu pozostają w silniku.

## Integracje Rust i Windows

W kodzie Rust wywołaj `ngine_core::chatmix::call(ngine_core::chatmix::Request::Step { delta: 2 })` poza wątkiem GUI i audio. [Typy i transport](../core/runtime/src/chatmix.rs) są wspólne dla klienta i dostawcy. [Adapter SteelNgine](../integrations/steel/engine/src/chatmix.rs) zmienia wyłącznie balans w głównej kolejce silnika.

Wersję ustala nazwa lokalnego potoku `\\.\pipe\nginehub-chatmix-v1`. W jednej sesji Windows serwer obsługuje jeden rozkaz na połączenie. Po zestawieniu połączenia wyślij w ciągu 300 ms jeden wiersz JSON i LF, odczytaj jeden wiersz odpowiedzi, potwierdź pustym wierszem LF i zamknij potok. Dla kolejnego rozkazu klient otwiera nowe połączenie. `stream` obsługuje ten cykl automatycznie.
