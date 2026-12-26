# DarkNgine na Windows

DarkNgine odczytuje ustawienia klawiatur i myszy Dark Project i zapisuje je w ich pamięci. Pod tą marką kryje się kilka platform, każda z własnym protokołem.

## Klawiatury

| Klawiatury | USB | Co można ustawić |
| --- | --- | --- |
| ALU104, ALU68A Zenith, ALU85A, Terra Nostra V2 | `05AC` i `0C45`, według nazwy USB | podświetlenie, klawisze, warstwa Fn, Snap Tap, blokady w trybie gry |
| ALU87 HE, ALU68A Relic, Terra Praesentis | `0C45:80AC`, `0C45:05AC`, `0C45:80F1` | to samo oraz odpytywanie, punkt zadziałania, Rapid Trigger i martwe strefy |
| ALU87A Violet, Midnight, Daylight, Bushido, Celestial, Delta, Fuji, Onionite | `342D:E40F`, `342D:E410` | trzy profile, podświetlenie, klawisze i warstwa Fn |
| DP One 87, ANSI i ISO | `1A2C:1514`, `1A2C:1513` | podświetlenie i klawisze |
| KD98A Sunset | `05AC:024F`, `05AC:0250` | podświetlenie |
| KD68B, KD83A, KD87A, KD104A | `0416:C345` | podświetlenie |
| KD83A i KD87A BFG Edition | `342D:E392`, `342D:E393` | podświetlenie |
| Terra Nova i Terra Nostra z oprogramowaniem Vial | `342D:E40B` | podświetlenie |

Pełna lista jest w [katalogu](../integrations/dark/src/catalog.rs). Protokoły opisują [SONiX](protocols/sonix.md), [QMK](protocols/qmk.md) i moduły w [protocols/](../integrations/dark/src/protocols/).

## Kolory z programu

Wspólne efekty wysyłamy tylko tam, gdzie znamy polecenia, które niczego nie zapisują. Wszystkie czekają na próbę na sprzęcie.

| Klawiatura | Diody | Po oddaniu świateł |
| --- | --- | --- |
| KD98A z nazwą USB `KD98` | każdy klawisz | zostaje ostatnia klatka |
| KD3B rev.2 `195D:2061` | każdy klawisz | zostaje ostatnia klatka |
| Terra Nova i Terra Nostra z Vial | każdy klawisz | wraca poprzedni efekt |
| KD83A i KD87A BFG Edition | jeden kolor całej klawiatury | wraca poprzedni efekt |

- KD98A i KD3B odzyskują własny efekt po odłączeniu. KD98A można też przełączyć, zapisując w panelu inny efekt. Panel uprzedza o tym pod nazwą klawiatury. Samo oddanie świateł niczego nie zapisuje, żeby nie zużywać pamięci.
- KD98A o nazwie `SUNS_ANSI_EN` ma inną numerację diod, której nikt nie sprawdził, więc zostaje przy efektach klawiatury.
- ALU87A i DP One zapisują każdy kolor w pamięci. W platformach SONiX i Witmod nikt nie potwierdził, że kolory na żywo ją omijają.

## Myszy

| Mysz | Kabel | Odbiornik | Najwyższe DPI |
| --- | --- | --- | ---: |
| Novus, Novus SE, Novus Pro | `3554:FB09`, `3554:FB06` | `3554:FB08`, `3554:FB0A`, `3554:FB07` | 26 000 |
| Novus Onionite | jak wyżej oraz `3554:F511` | jak wyżej oraz `3554:F5D5` | 26 000 albo 10 000, zależnie od wersji |
| Nexus | `3554:F53D` | `3554:F53E` | 26 000 |
| Nexus Ultra | `3554:FB05` | `3554:FB07` | 26 000 |
| ME4 Wireless | `25A7:FA7B` | `25A7:FA7C` | 26 000 |

Panel pokazuje poziomy DPI i ich kolory, częstotliwość odpytywania, wysokość podniesienia, debounce, prostowanie linii, uśpienie i baterię. Lista jest w [katalogu myszy](../integrations/dark/src/mice.rs), a rozmowę z myszą opisuje [compx.rs](../core/runtime/src/protocols/compx.rs).

Te same numery USB mają też myszy innych marek. Dlatego nazwa ma znak zapytania, a przed odczytem ustawień mysz musi podać numer producenta i modelu. Gdy się nie zgadza, program nic nie zapisuje.

- Mysz może pokazać się także w GeneNgine, bo Genesis Zircon XIII ma ten sam numer USB co ME4. Połączy się tylko z właściwą integracją.
- Częstotliwości powyżej 1000 Hz ani DPI powyżej limitu z tabeli nie zmieniamy. Mają inny zapis, którego nikt nie sprawdził.
- Światła i przycisków myszy jeszcze nie ustawisz. Programy producenta nie opisują znaczenia efektów, a kolejności przycisków w pamięci nie potwierdza żadne źródło.
- Programy producenta nie mówią, który numer to Novus SE, a który Pro.

## Tylko rozpoznawane

| Model | Powód |
| --- | --- |
| ALU87A Onionite przez odbiornik `342D:E411` | nikt nie sprawdził protokołu odbiornika |
| Terra Nova `0C45:8006` i Terra Nostra `FEFE:003D` z fabrycznym oprogramowaniem | starsza, inna odmiana protokołu |
| ALU87B Gamma | nie wiadomo, czy ustawienia są trwałe |
| Mysz ME4 One Wired `2EA8:2203` | zapis podmienia wszystkie ustawienia razem z przyciskami, a układu odczytu nikt nie potwierdził |

KD3B przyjmuje kolory z programu, ale ustawień nie zmienimy. Klawiatura nie pozwala ich odczytać, więc zapis skasowałby je bez ostrzeżenia.

Słuchawek i mikrofonów program nie wykrywa. Producent nie publikuje ich numerów USB. Pomijamy też konfigurator hub.darkproject.ru, bo jego twórcy zabraniają analizowania kodu.

## Źródła

- [Eclipse](https://github.com/patryksztuczka/eclipse), sprawdzony przez autora na ALU87A Onionite. Zapis zwykłej warstwy klawiszy znika, jeśli zaraz po nim klawiatura nie dostanie warstwy Fn. Integracja zawsze wysyła obie.
- [Fuji](https://github.com/CyberIce2077/fuji), sprawdzony przez autora na DP One 87 ISO. Potwierdza trwały zapis efektów i klawiszy.
- [KD98 w OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/merge_requests/3951). Potwierdza trwały zapis podświetlenia i ulotne kolory na żywo.
- [darkproject-kd3b-control](https://github.com/Akseleron/darkproject-kd3b-control), sprawdzony przez autora na KD3B rev.2, i [sterownik w OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/tree/master/Controllers/DarkProject). Opisują tylko kolory na żywo.
- [KD104A w OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/merge_requests/3411) i konfigurator [software.darkproject.eu](https://software.darkproject.eu/).
- Programy do myszy ze strony [darkproject.eu/drivers](https://darkproject.eu/drivers). Pliki rozpakowaliśmy i przeczytaliśmy bez uruchamiania. Pochodzą z nich numery USB, numery modeli i zakresy DPI, a biblioteka programu Novus potwierdza położenie ustawień w pamięci.

## Ograniczenia

- Działanie sprawdziliśmy na urządzeniach udawanych w testach. Nie mieliśmy fizycznego egzemplarza.
- Numer `0416:C345` mają też klawiatury Red Square. Program pyta klawiaturę o model i do obcej niczego nie zapisuje.
- Dwie wersje Terra używają numerów, które mają też panele numeryczne. Decyduje dokładna nazwa USB.
- Makra i kolory pojedynczych klawiszy zostają w pamięci bez zmian.
- Zapis klawiszy ALU87A zużywa pamięć klawiatury, więc odbywa się tylko po kliknięciu **Zapisz w urządzeniu**.

Testy uruchomisz poleceniem `cargo test --locked -p dark --lib`.
