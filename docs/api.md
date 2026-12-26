# Lokalne API NGineHub v1

Stream Deck, Home Assistant i własne skrypty mogą odczytywać urządzenia i baterie, zmieniać wspólne RGB, włączać zapisane wyglądy i zgłaszać zdarzenia do reguł powiadomień.

API jest domyślnie wyłączone. Włączysz je w **Ustawienia → Programy**. Hub musi działać, choćby w zasobniku.

- Adres: `http://127.0.0.1:47325`. Strony WWW są odrzucane, także przez własną nazwę domeny.
- Inne urządzenia w sieci domowej łączą się dopiero po osobnej zgodzie. Ruch nie jest szyfrowany, więc włączaj ją tylko w zaufanej sieci. Adresy spoza sieci prywatnej są zawsze odrzucane.
- Każdy program ma własny klucz: **tylko odczyt** albo **odczyt i sterowanie**. Hub zapisuje wyłącznie skrót klucza. Dostęp cofniesz jednym przyciskiem.

## Dostęp

Program sam prosi o zgodę i pokazuje kod. Ten sam kod widzisz w hubie.

```http
POST /v1/pair
{"name": "Mój skrypt", "access": "control"}

{"id": "5f…", "code": "123 456"}
```

Potem co sekundę pyta `GET /v1/pair/5f…`. Odpowiedź to `{"state": "waiting"}`, `{"state": "denied"}` albo `{"state": "allowed", "key": "ngine_…"}`. Klucz można odebrać raz, a prośba wygasa po trzech minutach. Naraz mogą czekać trzy prośby.

Jeśli program nie umie poprosić o dostęp, utwórz klucz w ustawieniach i wklej go ręcznie. Wszystkie dalsze żądania wymagają nagłówka `Authorization: Bearer ngine_…`.

## Polecenia

| Żądanie | Klucz | Działanie |
|---|---|---|
| `GET /v1` | bez klucza | wersja huba i API |
| `GET /v1/devices` | odczyt | urządzenia, marka, rodzaj i bateria |
| `GET /v1/effects` | odczyt | nazwy efektów, np. `wave` |
| `GET /v1/rgb` | odczyt | obecne wspólne RGB |
| `POST /v1/rgb` | sterowanie | zmienia tylko podane pola |
| `GET /v1/scenes` | odczyt | zapisane wyglądy |
| `POST /v1/scenes/{id}` | sterowanie | włącza wygląd |
| `POST /v1/events` | sterowanie | zgłasza zdarzenie do reguł |
| `GET /v1/stream` | odczyt | zdarzenia na żywo |

Pola wspólnego RGB: `enabled`, `effect`, `colour`, `accent`, `background` (kolory jako `[r, g, b]`, 0–255), `brightness`, `speed` i `intensity` (0,0–1,0). Nieznane pole to błąd 400.

`seconds` w `/v1/rgb` i `/v1/scenes/{id}` włącza wygląd na podany czas. Potem wraca poprzedni, chyba że w tym czasie ktoś go zmienił. Tak samo jest po ponownym uruchomieniu huba.

```powershell
$klucz = @{ Authorization = 'Bearer ngine_…' }
$hub = 'http://127.0.0.1:47325/v1'
(Invoke-RestMethod "$hub/devices" -Headers $klucz).devices | Format-Table name, kind, battery
$zmiana = '{"enabled": true, "effect": "solid", "colour": [0, 200, 120], "seconds": 5}'
Invoke-RestMethod "$hub/rgb" -Method Post -Headers $klucz -ContentType application/json -Body $zmiana
```

```sh
curl -H "Authorization: Bearer ngine_…" http://127.0.0.1:47325/v1/devices
```

## Zdarzenia i reguły

Program zgłasza zdarzenie, a użytkownik decyduje, co ma się stać. W **Ustawienia → Baterie → Powiadomienia** dodaj regułę z wyzwalaczem programu i wpisz nazwę zdarzenia. Reguła może pokazać powiadomienie, zgasić wspólne RGB albo włączyć zapisany wygląd, także na chwilę.

```json
{"event": "render_done", "title": "Blender", "text": "Scena gotowa"}
```

Odpowiedź `{"rules": 1}` mówi, ile reguł zareagowało. Limity: nazwa 60 znaków, tytuł 80, treść 300.

## Na żywo

`GET /v1/stream` to `text/event-stream`. Zdarzenie `devices` ma tę samą treść co `/v1/devices`, a `rgb` co `/v1/rgb`. Hub wysyła je po każdej zmianie. Co 20 sekund ciszy przychodzi pusty komentarz, więc dłuższa cisza oznacza zerwane połączenie. Po połączeniu odczytaj stan zwykłym żądaniem.

## Python

`NGineHub-API-SDK.zip` zawiera klienta [hub.py](../sdk/hub-api/hub.py) bez dodatkowych bibliotek, na licencji MIT.

```python
from hub import saved

hub = saved("Mój skrypt", control=True)  # przy pierwszym uruchomieniu prosi o zgodę
hub.event("render_done", text="Scena gotowa")
hub.rgb(effect="wave", seconds=5)
```

## Home Assistant

Włącz dostęp z sieci domowej, utwórz klucz do sterowania i podaj adres komputera:

```yaml
rest_command:
  nginehub_zdarzenie:
    url: "http://192.168.1.20:47325/v1/events"
    method: post
    headers:
      Authorization: !secret nginehub_klucz
    content_type: application/json
    payload: '{"event": "{{ event }}", "text": "{{ text }}"}'
```

W `secrets.yaml` wpisz `nginehub_klucz: "Bearer ngine_…"`.

## Błędy i limity

Błąd to `{"error": "…"}` z kodem 400 (treść), 401 (klucz), 403 (za mały dostęp albo strona WWW), 404, 413 (ponad 16 KiB), 429 lub 503 (hub zajęty, spróbuj ponownie). Limit to 30 żądań na sekundę na program i 32 połączenia naraz. Treść musi mieć `Content-Length`.
