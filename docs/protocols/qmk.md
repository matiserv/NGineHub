# Podświetlenie klawiatur QMK

[qmk.rs](../../core/runtime/src/protocols/qmk.rs) obsługuje Nubi NK68 CNC, Terra Nova i Terra Nostra z oprogramowaniem Vial oraz KD83A i KD87A BFG Edition z oprogramowaniem VIA.

Źródła to [quantum/vialrgb.c](https://github.com/vial-kb/vial-qmk/blob/vial/quantum/vialrgb.c), [quantum/via.c](https://github.com/qmk/qmk_firmware/blob/master/quantum/via.c) i [definicje VIA](https://github.com/the-via/keyboards/tree/master/v3/darkproject). Nie sprawdziliśmy działania na fizycznej klawiaturze.

Komunikacja używa strony `FF60`, użycia `61` i raportów po 32 bajty.

| Działanie | Vial | VIA |
| --- | --- | --- |
| Odczyt | `08 41` | `08 03` i numer wartości |
| Zmiana | `07 41`, efekt, tempo, barwa, nasycenie, jasność | `07 03`, numer wartości, dane |
| Trwały zapis | `09` | `09 03` |

W VIA wartość 1 to jasność, 2 efekt, 3 tempo, a 4 barwa i nasycenie. Vial ma dodatkowy tryb sterowania na żywo o numerze 1, więc dalsze efekty mają w VIA numer o jeden mniejszy.

Bez polecenia `09` zmiana znika po odłączeniu zasilania. Integracja nie wysyła `0B`, które uruchamia bootloader, ani poleceń kasujących pamięć.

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
- `08 44` w źródle używa tylko młodszego bajtu numeru, więc obsługujemy najwyżej 256 diod.
- Zapis z panelu w trakcie animacji na chwilę przywraca efekt klawiatury. Inaczej `09` utrwaliłoby tryb animacji.
- Gdy klawiatura została w trybie 1 po przerwanej pracy programu, oddajemy ją w stałym kolorze. Jej własny efekt wróci po odłączeniu.

Klawiatura Vial ma w numerze seryjnym USB znacznik `vial:f64c2b3c`. Windows podaje go bez otwierania urządzenia.
