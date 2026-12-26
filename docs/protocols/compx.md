# Myszy na elektronice Compx

Z tego protokołu korzysta Zircon XIII w [GeneNgine](../review-genesis.md), a tę samą mapę pamięci mają też myszy Dark Project, Lamzu, Pulsar, Endgame Gear WE ([AimNgine](../review-aim.md)) i Endorfy LIV Plus ([EndoNgine](../review-endorfy.md)). Kod jest w [compx.rs](../../core/runtime/src/protocols/compx.rs).

Opis powstał na podstawie projektu [zircon](https://github.com/Made47/zircon) (MIT), którego autor sprawdził go na Zirconie XIII. Nazwy poleceń uzupełnia [compx-mouse-tool](https://github.com/commitblyat/compx-mouse-tool). My nie sprawdziliśmy go na fizycznej myszy.

## Rozpoznanie

Te same numery USB mają myszy wielu marek, m.in. Pulsar, Lamzu, Redragon i AJAZZ. Dlatego mysz musi najpierw podać parę CID i MID zgodną z katalogiem. Do obcej wysyłamy tylko pytania o połączenie i o te numery, a jej pamięci nie czytamy.

Wyjątkiem są myszy z własnym numerem USB, których CID i MID nikt nie opisał: Endgame Gear WE i Endorfy LIV Plus. Dostają tylko polecenia z ich opisu, czyli `04`, `07` i `08`.

## Ramka

Ramka ma 17 bajtów: `08 polecenie 00 adres(2) długość dane(10) suma`. Suma to `55` minus wszystkie poprzednie bajty. W odpowiedzi trzeci bajt podaje stan, a zero oznacza powodzenie.

| Odmiana | Pytanie | Odpowiedź |
| --- | --- | --- |
| `Transport::Feature` | raport Feature `08`, strona `FF02` | raport Input `09`, strona `FF01` |
| `Transport::Output` | raport Output `08`, strona `FF02` | raport Input `08`, ta sama kolekcja |

Obie używają interfejsu 1. Gdy pytamy samą baterię, interfejs może być dowolny, a kolekcję wskazuje numer raportu.

| Polecenie | Znaczenie |
| --- | --- |
| `01` | przedstaw się: CID, MID i rodzaj połączenia |
| `02` | początek i koniec pracy z programem |
| `03` | czy mysz jest połączona |
| `04` | bateria: poziom w procentach i znak ładowania |
| `07`, `08` | zapis i odczyt pamięci, do 10 bajtów |

## Pamięć

Para to wartość i jej dopełnienie do `55`. Rekord to trzy bajty i suma.

| Adres | Zawartość |
| --- | --- |
| `00` | odpytywanie, para: `1` = 1000 Hz, `2` = 500, `4` = 250, `8` = 125, `10` = 2000, `20` = 4000, `40` = 8000 |
| `02`, `04` | liczba poziomów DPI i aktywny poziom liczony od zera, pary |
| `0A` | wysokość odrywania w milimetrach, para |
| `0C`–`2B` | 8 rekordów DPI |
| `2C`–`4B` | 8 rekordów z kolorem poziomu |
| `60`–`9F` | 16 rekordów przycisków |
| `A0`–`A6` | podświetlenie: efekt, RGB, tempo, jasność, suma |
| `A9`, `AD`, `AF` | debounce w ms, uśpienie w dziesiątkach sekund, prostowanie ruchu, pary |
| od `100` | klawisze przypisane przyciskom, po 32 bajty |

Zapis czyta pamięć, zmienia tylko wybrane pola i każde od razu sprawdza odczytem. Na końcu porównuje cały opis. Pole z błędną sumą nie pojawia się w panelu i zostaje bez zmian.

## Różnice między rodzinami

Opisuje je `Layout`, a zwykły układ to `Layout::USUAL`.

| Rodzina | Różnica |
| --- | --- |
| Lamzu `25A7` | mysz pomija czas uśpienia, więc go nie pokazujemy |
| Pulsar `3554` | uśpienie pod adresem `B7`, najwyżej 180 × 10 s; mysz pomija liczbę poziomów DPI i aktywny poziom |
| Pulsar CrazyLight `3710` | uśpienie pod `AD` i `B7`; DPI co 10 do 10 000, a wyżej co 50 ze znacznikiem `22`; odcięcie `3` = 0,7 mm |
| Endgame Gear WE | pamięć po 8 bajtów, bez powitania |
| Endorfy LIV Plus | bez powitania, potwierdzone tylko poziomy DPI, odpytywanie i debounce |

Najwyższe odpytywanie Pulsara podaje rodzaj połączenia z odpowiedzi `01`: `1` = 4000 Hz, `3` i `5` = 8000 Hz, `4` = 2000 Hz, inne = 1000 Hz.

`CompxBattery` pyta mysz tylko o baterię i niczego nie zapisuje. Używamy go tam, gdzie układu pamięci nikt nie sprawdził.

## Czego integracja nie wysyła

Kody `05`, `09`, `0D` i `13` służą do parowania, kasowania pamięci i aktualizacji oprogramowania. W kodzie nie ma sposobu, żeby je wysłać. Nie zapisujemy też makr ani serii kliknięć.

## Trwałość

Ustawienia leżą w pamięci EEPROM pod adresami, które można odczytać ponownie.
