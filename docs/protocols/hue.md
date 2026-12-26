# Philips Hue

Z tego protokołu korzysta LumiNgine. Kod jest w [hue.rs](../../integrations/network/src/hue.rs) i katalogu [hue](../../integrations/network/src/hue/).

Opis powstał z publicznego kodu innych programów. Oficjalna dokumentacja Entertainment API wymaga konta, więc jej nie czytaliśmy. Nie sprawdziliśmy połączenia z prawdziwym mostkiem.

## Znajdowanie mostka

Program pyta w sieci lokalnej przez mDNS o usługę `_hue._tcp.local`. Numer mostka jest w rekordzie TXT `bridgeid`. Adres pochodzi z rekordu A, a bez niego z nadawcy odpowiedzi. Adresy spoza sieci domowej są pomijane. Strony `discovery.meethue.com` program nie używa, bo wysłałby zapytanie do zewnętrznej usługi.

## Parowanie

Po naciśnięciu przycisku na mostku program wysyła `POST /api` z polami `devicetype` i `generateclientkey`. Odpowiedź zawiera:

| Pole | Do czego służy |
| --- | --- |
| `username` | klucz programu, wysyłany w nagłówku `hue-application-key` |
| `clientkey` | 32 cyfry szesnastkowe, czyli klucz strumienia |

Błąd `101` oznacza, że nikt nie nacisnął przycisku.

## Certyfikat

Mostek ma certyfikat wystawiony na swój numer, a nie na adres. Podczas parowania program zapamiętuje jego odcisk SHA-256 i później przyjmuje tylko ten certyfikat. Sprawdza go przed wysłaniem klucza. Zabezpieczenie nie obejmuje samego parowania: ktoś, kto już wtedy podszywa się w sieci pod mostek, zostałby zapamiętany zamiast niego.

Aktualizacja mostka może zmienić certyfikat. Program odmówi wtedy połączenia i mostek trzeba sparować jeszcze raz.

## Strefy

Wszystkie ścieżki są w API 2 i idą przez HTTPS.

| Zapytanie | Wynik |
| --- | --- |
| `GET /auth/v1` | numer programu w nagłówku `hue-application-id` |
| `GET /clip/v2/resource/entertainment_configuration` | strefy, kanały, położenie lamp i stan |
| `PUT …/entertainment_configuration/{id}` z `{"action":"start"}` | włącza strumień |
| ten sam adres z `{"action":"stop"}` | wyłącza strumień |

Są to jedyne polecenia, jakie wysyła program. Nie zmienia lamp, scen ani ustawień mostka.

Położenie ma osie od −1 do 1: `x` od lewej do prawej, `y` od tyłu do przodu, `z` od podłogi do sufitu. Na mapie widać pokój z góry, z przodem na górze. Gdy lampy bardziej różnią się wysokością niż odległością, na przykład wokół ekranu, mapa pokazuje je od przodu.

Gdy `status` to `active`, pole `active_streamer.rid` wskazuje program, który świeci strefą. Jeśli to nie my, program niczego nie włącza.

## Strumień

Port UDP 2100, DTLS 1.2, zestaw `TLS_PSK_WITH_AES_128_GCM_SHA256`. Nazwą klucza jest `hue-application-id`, a kluczem `clientkey` zamieniony na 16 bajtów. W środku są ramki HueStream 2:

| Bajty | Zawartość |
| --- | --- |
| 0–8 | tekst `HueStream` |
| 9–10 | wersja `02 00` |
| 11 | numer kolejny |
| 12–13 | zera |
| 14 | `00`, czyli kolory RGB |
| 15 | zero |
| 16–51 | numer strefy jako tekst, 36 znaków |
| od 52 | po 7 bajtów na kanał: numer oraz R, G, B po 16 bitów, starszy bajt pierwszy |

Ramka mieści 20 kanałów. Większą strefę program dzieli na kilka ramek.

- Hub wysyła klatkę tylko po zmianie, a mostek kończy strumień po 10 sekundach ciszy. Osobny wątek powtarza więc ostatnią klatkę: przez sekundę po zmianie co 20–30 ms, a potem cztery razy na sekundę.
- Co 15 sekund program pyta, czy strefa nadal należy do niego. Jeśli ktoś ją wyłączył albo zajął, oddaje ją i czeka na zmianę wyglądu.
- Po awarii sieci albo uśpieniu komputera łączy się ponownie co 10 sekund.
- Przy oddaniu świateł wysyła pożegnanie DTLS i `stop`. Przywrócenie poprzedniego stanu lamp należy do mostka.

## Biblioteka DTLS

| Biblioteka | Ocena w grudniu 2026 |
| --- | --- |
| `rtc-dtls` 0.21 | wybrana: ma potrzebny zestaw szyfrów, nie potrzebuje środowiska async, częste wydania (ostatnie z grudnia 2026), MIT lub Apache-2.0 |
| `dimpl` 0.10 | żywa, ale z kluczem PSK ma tylko AES-CCM-8 i ChaCha20 |
| `webrtc-dtls` 0.12 | ma ten zestaw, ale wymaga Tokio, a ostatnie wydanie jest z maja 2025 |
| `mbedtls` 0.13 | buduje bibliotekę C przez CMake |
| `openssl` | wymaga budowania OpenSSL |

W bazie RustSec nie ma ostrzeżeń dla `rtc-dtls`. Nie znaleźliśmy też informacji o niezależnym audycie. Kryptografię dla DTLS i HTTPS dostarcza `aws-lc-rs`.

Klient połączył się na tym samym komputerze z `openssl s_server` (OpenSSL 3.5): z ciasteczkiem DTLS, z podpowiedzią nazwy klucza i bez niej oraz bez rozszerzenia Extended Master Secret. Testy w repozytorium używają udawanego mostka, w którym drugą stroną DTLS jest ta sama biblioteka.

## Czego nie wiemy

- Czy mostek przyjmuje połączenie dokładnie tak jak OpenSSL.
- Czy przy przejęciu strefy przez inny program mostek wysyła pożegnanie DTLS. Dlatego program pyta o strefę osobno.
- Czy Bridge Pro mieści w ramce więcej niż 20 kanałów.

## Źródła

- [Hyperion](https://github.com/hyperion-project/hyperion.ng/blob/master/libsrc/leddevice/dev_net/LedDevicePhilipsHue.cpp): ramki, `/auth/v1`, port, szyfr, 10 sekund ciszy i 20 kanałów
- [Q42.HueApi](https://github.com/michielpost/Q42.HueApi/tree/master/src/HueApi.Entertainment): ramki, podział po 20 kanałów i znaczenie osi
- [hue-entertainment-pykit](https://github.com/hrdasdominik/hue-entertainment-pykit): nazwa klucza strumienia
- [HueEntertainmentKit](https://github.com/adeze/HueEntertainmentKit): właściciel strefy
- [OpenHue API](https://github.com/openhue/openhue-api/tree/main/src/entertainment_configuration): pola strefy i polecenia `start` oraz `stop`
- [aiohue](https://github.com/home-assistant-libs/aiohue): parowanie i `active_streamer`
- [diyHue](https://github.com/diyhue/diyHue/blob/master/BridgeEmulator/services/entertainment.py): odczyt ramek po stronie mostka
- [RFC 6762](https://www.rfc-editor.org/rfc/rfc6762), [RFC 6347](https://www.rfc-editor.org/rfc/rfc6347), [RFC 4279](https://www.rfc-editor.org/rfc/rfc4279) i [RFC 5487](https://www.rfc-editor.org/rfc/rfc5487): mDNS, DTLS 1.2 i klucze PSK
