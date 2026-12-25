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

Klawiatura Vial ma w numerze seryjnym USB znacznik `vial:f64c2b3c`. Windows podaje go bez otwierania urządzenia.
