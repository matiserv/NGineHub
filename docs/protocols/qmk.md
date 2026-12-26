# Klawiatury QMK

[qmk.rs](../../core/runtime/src/protocols/qmk.rs) obsługuje Nubi NK68 CNC, Terra Nova i Terra Nostra z oprogramowaniem Vial, KD83A i KD87A BFG Edition z oprogramowaniem VIA oraz każdą inną klawiaturę QMK z Vial lub VIA. Tych ostatnich używa integracja [QmkNgine](../review-via.md).

Źródła to [quantum/vialrgb.c](https://github.com/vial-kb/vial-qmk/blob/vial/quantum/vialrgb.c), [quantum/via.c](https://github.com/qmk/qmk_firmware/blob/master/quantum/via.c) i [definicje VIA](https://github.com/the-via/keyboards/tree/master/v3/darkproject). Nie sprawdziliśmy działania na fizycznej klawiaturze.

Komunikacja używa strony `FF60`, użycia `61` i raportów po 32 bajty.

| Działanie | Vial | VIA |
| --- | --- | --- |
| Odczyt | `08 41` | `08 03` i numer wartości |
| Zmiana | `07 41`, efekt, tempo, barwa, nasycenie, jasność | `07 03`, numer wartości, dane |
| Trwały zapis | `09` | `09 03` |

W VIA wartość 1 to jasność, 2 efekt, 3 tempo, a 4 barwa i nasycenie. Vial ma dodatkowy tryb sterowania na żywo o numerze 1, więc dalsze efekty mają w VIA numer o jeden mniejszy.

Zapis `09` idzie dopiero wtedy, gdy odczyt pokaże wysłane wartości. Gdy firmware ich nie przyjął, wracają poprzednie.

Bez polecenia `09` zmiana znika po odłączeniu zasilania. Integracja nie wysyła `0B`, które uruchamia bootloader, ani poleceń kasujących pamięć. [port.rs](../../core/runtime/src/protocols/qmk/port.rs) ma listę dozwolonych poleceń i kodów klawiszy. Reszty nie wyśle nawet przez pomyłkę.

## Kolory na żywo

Klatki idą do pamięci roboczej, więc [live.rs](../../core/runtime/src/protocols/qmk/live.rs) nigdy nie wysyła `09`.

| Krok | Vial | VIA |
| --- | --- | --- |
| Sprawdzenie | `08 40` najwyższa jasność, `08 42` lista efektów, która musi zawierać 1 | brak |
| Układ diod | `08 43` liczba diod, `08 44` i numer: x, y, flagi, wiersz, kolumna | cała klawiatura to jedna strefa |
| Klawisz diody | `04 00`, wiersz, kolumna: kod z pierwszej warstwy | brak |
| Przejęcie | `08 41`, potem `07 41 01 00` z tempem, barwą, nasyceniem i jasnością klawiatury | odczyt wartości 1–4, potem `07 03 02 01` |
| Klatka | `07 42`, numer pierwszej diody (2 bajty), liczba do 9, dalej barwa, nasycenie i jasność każdej diody | `07 03 04`, barwa, nasycenie, potem `07 03 01`, jasność |
| Oddanie | `07 41` z poprzednim efektem | poprzednie wartości 2, 3, 4 i 1 |

- Wysyłamy tylko diody, które zmieniły kolor. Po błędzie następna klatka idzie w całości.
- Dioda bez znanego klawisza, na przykład Fn albo pod obudową, bierze kolor od najbliższej.
- Klawiatura spoza listy modeli dostaje kolor każdej diody osobno, w kolejności firmware'u.
- `08 44` w źródle używa tylko młodszego bajtu numeru, więc obsługujemy najwyżej 256 diod.
- Zapis z panelu w trakcie animacji na chwilę przywraca efekt klawiatury. Inaczej `09` utrwaliłoby tryb animacji.
- Gdy klawiatura została w trybie 1 po przerwanej pracy programu, oddajemy ją w stałym kolorze. Jej własny efekt wróci po odłączeniu.

Klawiatura Vial ma w numerze seryjnym USB znacznik `vial:f64c2b3c`. Windows podaje go bez otwierania urządzenia.

## Nieznany model

Kolekcję `FF60`, `61` mają także urządzenia bez QMK. [presence.rs](../../core/runtime/src/protocols/qmk/presence.rs) szuka jej w opisach Windows, bez otwierania urządzeń. Potem [keymap.rs](../../core/runtime/src/protocols/qmk/keymap.rs) pyta w tej kolejności i do końca niczego nie zmienia:

| Pytanie | Poprawna odpowiedź |
| --- | --- |
| `FE 00`, tylko ze znacznikiem Vial | protokół Vial 0–6 (4 bajty) i niezerowy numer układu (8 bajtów) |
| `FE 05`, tylko ze znacznikiem Vial | drugi bajt inny niż 1. Podczas odblokowywania klawiatura odsyła pytania bez odpowiedzi |
| `FE 01`, tylko ze znacznikiem Vial | rozmiar opisu układu, od 1 bajta do 32 KiB |
| `01` | `01`, wersja VIA od 9 do 13 (2 bajty), dalej same zera |

### Podświetlenie

Vial najpierw dostaje pytanie `08 40`. Gdy nie ma VialRGB, a także w każdej klawiaturze VIA, program szuka jasności:

| Wersja VIA | Zapytanie | Części w kolejności szukania |
| --- | --- | --- |
| od 11 | `08`, kanał, numer | matryca RGB `3`, obudowa `2`, jednokolorowa matryca `5`, zwykłe podświetlenie `1` |
| do 10 | `08`, numer | obudowa od `80`, zwykłe podświetlenie od `09` |

Firmware bez danej części odsyła pytanie bez zmian albo `FF`. Dlatego program pyta dwa razy z innym wypełnieniem. Jeśli za każdym razem przychodzi co innego, to było tylko echo.

- Numery efektów zależą od opcji kompilacji. Pewne są tylko 0 (zgaszone) i 1 (stały kolor), więc pozostałe mają na liście same numery.
- Do wersji 10 klawiatura nie mówi, że podświetlenie jest zgaszone. Gasi je jasność 0%.
- Tempo jest tylko w matrycach. W podświetleniu obudowy większość efektów ma je w numerze.

### Klawisze

| Działanie | Bajty |
| --- | --- |
| Opis układu | `FE 02`, strona (2 bajty, młodszy pierwszy): 32 bajty archiwum XZ |
| Wariant układu | `02 02`: 4 bajty, starszy pierwszy |
| Liczba warstw | `11` |
| Odczyt warstwy | `12`, adres (2 bajty), długość do 28 |
| Odczyt klawisza | `04`, warstwa, wiersz, kolumna |
| Zmiana klawisza | `05`, warstwa, wiersz, kolumna, kod (2 bajty) |

`05` zapisuje klawisz od razu na stałe. Program wysyła tylko klawisze, które użytkownik zmienił, i zaraz je odczytuje. Kody warstw zależą od protokołu Vial:

| | Vial do 5 | Vial 6 |
| --- | --- | --- |
| Warstwa podczas trzymania | `5100` | `5220` |
| Włącz lub wyłącz warstwę | `5300` | `5260` |
| Przyciski myszy | `F4` | `D1` |

Kodów bootloadera, restartu i kasowania ustawień nie ma na liście i transport ich nie przepuści.

Źródła tej części to [via.c w QMK](https://github.com/qmk/qmk_firmware/blob/master/quantum/via.c), [vial.c i via.c w Vial](https://github.com/vial-kb/vial-qmk/tree/vial/quantum), [vial-gui](https://github.com/vial-kb/vial-gui) i [aplikacja VIA](https://github.com/the-via/app).
