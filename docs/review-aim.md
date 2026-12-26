# AimNgine na Windows

AimNgine rozmawia z myszami Lamzu, Pulsar i Endgame Gear bez programów producentów. Ustawienia trafiają do pamięci myszy. Pełna lista z numerami USB jest w [katalogu](../integrations/aim/src/catalog.rs), a protokoły w [protocols/](../integrations/aim/src/protocols/) i we wspólnym [compx.rs](../core/runtime/src/protocols/compx.rs).

**Nic z tej listy nie było jeszcze sprawdzone na naszym sprzęcie.** Bajty pochodzą z opisów poniżej, a testy sprawdzają je na myszach udawanych w pamięci.

## Co można ustawić

| Myszy | Protokół | Ustawienia |
| --- | --- | --- |
| Lamzu Atlantis (pierwszy), kabel i odbiornik `25A7:FA7B`, `FA7C` | [Compx](protocols/compx.md) | poziomy DPI, odpytywanie do 1000 Hz, wysokość odcięcia, prostowanie linii, debounce, przyciski, bateria |
| Lamzu Atlantis OG V2, Mini i Nordic, Thorn, Maya, Paro `3554:F50F`, `F50D`, `F510` | Compx | jak wyżej i uśpienie; odpytywanie do 4000 Hz przez odbiornik 4K |
| Pulsar X2, X2V2, X2H, X2A, Xlite, Xlite V3 `3554:F507`–`F509` | Compx | poziomy DPI, odpytywanie do 4000 Hz, wysokość odcięcia, prostowanie linii, debounce, uśpienie, przyciski, bateria |
| Pulsar CrazyLight, TenZ, Susanto-X, ZywOo The Chosen, Feinmann Noctua i inne za odbiornikiem 8K `3710` | Compx | jak wyżej bez przycisków, odpytywanie do 8000 Hz |
| Endgame Gear OP1we, XM2we `3367:1960`–`1962` | Compx | poziomy DPI, odpytywanie, wysokość odcięcia, bateria |
| Lamzu od 2024 roku: Inca, Maya X, Maya M, Aurora, Tachi, Thorn V2, Atlantis Champion, Orcus i inne `37B0`, `373E` | własny Lamzu | poziomy DPI, odpytywanie, wysokość odcięcia, prostowanie linii, debounce, uśpienie, bateria |
| Endgame Gear OP1 8K, XM2 8K i ich wersje v2, Purple Frost | własny Endgame | poziomy DPI i ich liczba, odpytywanie do 8000 Hz, wysokość odcięcia, prostowanie linii, debounce, przyciski |

Myszy te nie mają oświetlenia, którym mógłby sterować program.

## Tylko bateria

| Myszy | Powód |
| --- | --- |
| Pulsar X2 V3, X2A V3, Feinmann F01 i ich odbiorniki `3710:34xx`, `5402`–`5404` | zapis ustawień opisuje jedno źródło, które go nie sprawdziło |
| Pulsar Pro, ZywOo The Chosen X | znane jest tylko pytanie o baterię |
| Odbiornik 4K Endgame Gear dla OP1w i XM2w | układ ustawień ma jedno źródło |

## Tylko rozpoznawane

| Mysz | Powód |
| --- | --- |
| Pulsar X2 pierwszej serii `25A7` | źródła nie podają, jakim numerem przedstawia się mysz, a z tych numerów USB korzysta wiele marek |
| Endgame Gear OP1w i XM2w 4K na kablu | układ ustawień ma jedno źródło |
| Endgame Gear EL1 | jedno źródło i inny zapis wysokości odcięcia |
| Endgame Gear XM1r, OP1, OP1 RGB | starsza elektronika, której nikt nie sprawdził na sprzęcie |

Klawiatury KB65HE nie ma w katalogu, bo nie znaleźliśmy jej numeru USB ani opisu protokołu.

## Wspólne numery USB

- Pod `25A7:FA7B` i `FA7C` występują też Genesis, Dark Project, Redragon i inni. AimNgine zgłasza taką mysz tylko wtedy, gdy nazwa produktu USB zawiera „Lamzu” albo „Pulsar”.
- `373E` mają też myszy innych marek, dlatego katalog wymienia tylko numery Lamzu. Tryby aktualizacji Lamzu (`37B0:0002`, `0004`, `0008`, `000A`) pomijamy.
- Mysz Compx musi się jeszcze przedstawić parą CID i MID z katalogu. Wyjątkiem są OP1we i XM2we, bo mają własny numer producenta.

## Pamięć i bezpieczeństwo

- Nowsze Lamzu przyjmuje poziomy DPI tylko całą tabelą. Program czyta ją przed zapisem i zmienia wybrany poziom, w obu osiach naraz.
- Endgame Gear 8K trzyma wszystko w jednym raporcie o długości 1041 bajtów. Program odczytuje go, zmienia tylko wybrane bajty i odsyła resztę bez zmian.
- Starsze OP1 8K i XM2 8K nie łączą 8000 Hz z Motion Sync. Po wyborze 8000 Hz program wyłącza tę funkcję i mówi o tym w panelu.
- Program nie ma poleceń parowania, przywracania ustawień ani aktualizacji. Pilnują tego testy listy dozwolonych poleceń.

## Czego panel nie pokazuje

- Motion Sync, Ripple Control, kąt czujnika, tryb wyczynowy i tryb do szklanych podkładek. Wspólny opis urządzeń nie ma jeszcze takich ustawień, więc zostają bez zmian.
- DPI powyżej 30 000 w Pulsarach i kroki po 10 DPI w Endgame Gear v2 i CrazyLight. Suwak ma jeden krok w całym zakresie, więc wybiera co 50.
- Lewy przycisk w Endgame Gear 8K, bo źródła różnią się co do niego w trybie dla leworęcznych. Przyciski 4 i 5 to boczne, których kolejność źródła podają odwrotnie.
- Liczba i aktywny poziom DPI w Pulsarach. Mysz zapisuje te pola, ale ich nie stosuje.

## Czego nie wiadomo

- Czy myszy CrazyLight innych serii niż sprawdzona mają dokładnie ten sam układ pamięci. Numery ich modeli podaje program producenta.
- W Endgame Gear 8K część opisów podaje, że po odczycie ustawienia przychodzą pod innym numerem raportu. Panel zgłosi wtedy błąd odczytu i niczego nie zapisze.
- Na kablu Pulsar V3 nie mówi, czy się ładuje. Panel zakłada, że tak.

## Źródła

Z tych projektów pochodzą fakty o protokołach. Kodu nie kopiowaliśmy.

- [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol): Lamzu, Pulsar i Endgame Gear, z zapisami rozmów z prawdziwymi myszami.
- [lamzu-cfg](https://github.com/LeadSun/lamzu-cfg): starsze Lamzu.
- [pulsar-mouse-linux](https://github.com/packerlschupfer/pulsar-mouse-linux): Pulsar Compx i XS-1.
- [Wireless-Device-Battery-Monitor](https://github.com/ferloom/Wireless-Device-Battery-Monitor): bateria Pulsar i Endgame Gear.
- [vole](https://github.com/johanneszab/vole), UnofficialEGGMouseConfig i [mouse-web-driver](https://github.com/Maciek-Hetman/mouse-web-driver): Endgame Gear 8K i 4K. Autor ostatniego sprawdził OP1 8K v2.

Testy uruchomisz poleceniem `cargo test --locked -p aim --lib`.
