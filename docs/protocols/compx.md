# Myszy na elektronice Compx

Z tego protokołu korzysta Zircon XIII w [GeneNgine](../review-genesis.md), a tę samą mapę pamięci mają też myszy Dark Project. Kod jest w [compx.rs](../../core/runtime/src/protocols/compx.rs).

Opis powstał na podstawie projektu [zircon](https://github.com/Made47/zircon) (MIT), którego autor sprawdził go na Zirconie XIII. Nazwy poleceń uzupełnia [compx-mouse-tool](https://github.com/commitblyat/compx-mouse-tool). My nie sprawdziliśmy go na fizycznej myszy.

## Rozpoznanie

Te same numery USB mają myszy wielu marek, m.in. Pulsar, Lamzu, Redragon i AJAZZ. Dlatego mysz musi najpierw podać parę CID i MID zgodną z katalogiem. Do obcej wysyłamy tylko pytania o połączenie i o te numery, a jej pamięci nie czytamy.

## Ramka

Ramka ma 17 bajtów: `08 polecenie 00 adres(2) długość dane(10) suma`. Suma to `55` minus wszystkie poprzednie bajty. W odpowiedzi trzeci bajt podaje stan, a zero oznacza powodzenie.

| Odmiana | Pytanie | Odpowiedź |
| --- | --- | --- |
| `Transport::Feature` | raport Feature `08`, strona `FF02` | raport Input `09`, strona `FF01` |
| `Transport::Output` | raport Output `08`, strona `FF02` | raport Input `08`, ta sama kolekcja |

Obie używają interfejsu 1.

| Polecenie | Znaczenie |
| --- | --- |
| `01` | przedstaw się: CID i MID |
| `02` | początek i koniec pracy z programem |
| `03` | czy mysz jest połączona |
| `04` | bateria |
| `07`, `08` | zapis i odczyt pamięci, do 10 bajtów |

## Pamięć

Para to wartość i jej dopełnienie do `55`. Rekord to trzy bajty i suma.

| Adres | Zawartość |
| --- | --- |
| `00` | odpytywanie, para: `1` = 1000 Hz, `2` = 500, `4` = 250, `8` = 125 |
| `02`, `04` | liczba poziomów DPI i aktywny poziom liczony od zera, pary |
| `0A` | wysokość odrywania w milimetrach, para |
| `0C`–`2B` | 8 rekordów DPI |
| `2C`–`4B` | 8 rekordów z kolorem poziomu |
| `60`–`9F` | 16 rekordów przycisków |
| `A0`–`A6` | podświetlenie: efekt, RGB, tempo, jasność, suma |
| `A9`, `AD`, `AF` | debounce w ms, uśpienie w dziesiątkach sekund, prostowanie ruchu, pary |
| od `100` | klawisze przypisane przyciskom, po 32 bajty |

Zapis czyta pamięć, zmienia tylko wybrane pola i każde od razu sprawdza odczytem. Na końcu porównuje cały opis. Pole z błędną sumą nie pojawia się w panelu i zostaje bez zmian.

## Czego integracja nie wysyła

Kody `05`, `09`, `0D` i `13` służą do parowania, kasowania pamięci i aktualizacji oprogramowania. W kodzie nie ma sposobu, żeby je wysłać. Nie zapisujemy też makr ani serii kliknięć.

## Trwałość

Ustawienia leżą w pamięci EEPROM pod adresami, które można odczytać ponownie.
