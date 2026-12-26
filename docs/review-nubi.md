# NubiNgine na Windows

NubiNgine odczytuje ustawienia klawiatur Nubi i zapisuje je w ich pamięci. Po zapisie działają bez programu, także na innym komputerze.

| Model | USB | Co można ustawić |
| --- | --- | --- |
| NK68 Pro, ANSI i ISO | `05AC:024F`, `05AC:0256`, `0C45:80AF` | podświetlenie, klawisze, warstwa Fn, Snap Tap, blokady w trybie gry |
| NK68 Pro przez odbiornik | `0C45:FEFE` | to samo, bateria i wygaszanie po bezczynności |
| NK84, ANSI i ISO | `0C45:8009`, `0C45:800A` | jak NK68 Pro |
| NK68 HE, NK84 HE, NK87 HE | `0C45:80C9`, `0C45:80D6`, `0C45:80D7` | jak NK68 Pro oraz odpytywanie, punkt zadziałania, Rapid Trigger, martwe strefy i kalibracja |
| NK87 | `0C45:8016` | jak NK68 Pro, ale światło jest tylko białe |
| NK68 CNC | dowolny numer ze znacznikiem Vial | podświetlenie |

NK68 CNC przyjmuje też wspólne efekty z programu. Kolory idą do pamięci roboczej, a po wyłączeniu wraca poprzedni efekt. Pozostałe modele zostają przy efektach zapisanych w klawiaturze, bo nikt nie sprawdził, czy kolory na żywo omijają w nich pamięć.

Listę nazw USB zawiera [katalog](../integrations/nubi/src/catalog.rs). Protokoły opisują [SONiX](protocols/sonix.md) i [QMK](protocols/qmk.md).

## Ograniczenia

- Działanie sprawdziliśmy na klawiaturach udawanych w testach. Nie mieliśmy fizycznego egzemplarza.
- Kolory na żywo w NK68 CNC powstały według kodu Vial i czekają na próbę. Działają tylko wtedy, gdy oprogramowanie klawiatury ma tryb bezpośredni.
- Punkt zadziałania i Rapid Trigger ustawiasz dla wszystkich klawiszy naraz. Zapis zastępuje wartości nadane wcześniej pojedynczym klawiszom.
- Makra, kolory pojedynczych klawiszy, DKS i Mod Tap pozostają w pamięci bez zmian. Zmienisz je w konfiguratorze producenta.
- Klawisza Fn nie można przypisać na nowo, żeby nie stracić dostępu do jego warstwy.
- NK68 CNC nie ma w publicznych źródłach numeru USB. Rozpoznajemy ją po nazwie zawierającej `NK68` i znaczniku Vial.
- Myszy NM1 i NM2, słuchawek NH1 oraz mikrofonu NMIC1 nie obsługujemy. Nie znaleźliśmy ich numerów USB ani protokołu.

Testy uruchomisz poleceniem `cargo test --locked -p nubi --lib`.
