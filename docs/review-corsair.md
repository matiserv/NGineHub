# CorsNgine na Windows

CorsNgine rozmawia z peryferiami Corsaira bez iCUE. Obsługuje trzy protokoły: Bragi w nowszych urządzeniach, NXP w starszych i osobny protokół słuchawek Void. O wyborze kolekcji HID decyduje strona użycia, a długości raportów podaje Windows.

**Nic z tej listy nie było jeszcze sprawdzone na sprzęcie.** Bajty pochodzą z opisów poniżej, a testy sprawdzają je na urządzeniach udawanych w pamięci.

## Co można ustawić

| Urządzenia | Protokół | Ustawienia | Kolory z programu |
| --- | --- | --- | --- |
| SABRE RGB PRO, HARPOON RGB Wireless, IRONCLAW RGB Wireless i SE, DARK CORE RGB PRO SE | Bragi, kablem | bieżąca czułość, prostowanie linii, odpytywanie, uśpienie, bateria | tak, ale bez przycisków DPI i profilu |
| Pozostałe myszy Bragi: M55, M65 ULTRA, M75, KATAR PRO, NIGHTSABRE, DARKSTAR, SCIMITAR ELITE | Bragi, kablem | jak wyżej | nie |
| Myszy za odbiornikiem SLIPSTREAM | Bragi | jak wyżej, bez odpytywania | nie |
| MM700 RGB i 3XL | Bragi | jasność | tak |
| K60 RGB PRO, K60 PRO SE, K60 PRO Low Profile, K70 RGB PRO | Bragi | jasność, odpytywanie, blokada klawisza Windows | tak, ale klawisze multimediów, jasności i profilu mogą nie działać |
| Pozostałe klawiatury Bragi: K55, K57, K65, K70, K95 XT, K100, MAKR 75, VANGUARD | Bragi | jak wyżej oraz uśpienie i bateria w modelach bezprzewodowych | nie |
| VIRTUOSO, VIRTUOSO SE i XT, HS80, HS55 Wireless | Bragi | bateria, jasność, uśpienie | nie |
| HS80 MAX, VOID Wireless V2, VIRTUOSO MAX | Bragi | jak wyżej i odsłuch mikrofonu, a w MAX także wyciszanie | nie |
| VOID, VOID PRO, VOID ELITE, HS70 | Void | odsłuch mikrofonu, bateria | nie |
| IRONCLAW RGB, GLAIVE, HARPOON RGB PRO, M65 PRO, M65 ELITE, NIGHTSWORD | NXP | poziomy DPI i ich kolory, wysokość podniesienia, prostowanie linii, odpytywanie | tak, ale bez przycisków DPI, snajpera i profilu |
| SCIMITAR RGB, PRO i ELITE | NXP | jak wyżej | nie |
| HARPOON RGB, M65 RGB, SABRE RGB, KATAR | NXP | odpytywanie, bo źródła nie podają zakresu czujnika | nie |
| K65 LUX, K65 RAPIDFIRE, K70 LUX RGB, STRAFE RGB | NXP | odpytywanie | tak |
| Pozostałe klawiatury NXP: K55, K63, K65, K68, K70, K70 MK.2, K95, K95 PLATINUM, STRAFE | NXP | odpytywanie | nie |
| MM800 RGB POLARIS, ST100 RGB | NXP | brak | tak |

Pełna lista z numerami USB jest w [katalogu](../integrations/corsair/src/catalog.rs), a protokoły w [protocols/](../integrations/corsair/src/protocols/). Właściwości, której urządzenie Bragi nie zna, panel nie pokazuje.

## Pamięć urządzenia

- Myszy NXP zapisują poziomy DPI, kolory, wysokość podniesienia i prostowanie linii w swojej pamięci. Panel odczytuje je i sprawdza po zapisie.
- Myszy Bragi trzymają poziomy DPI w pliku profilu, którego formatu nikt nie opisał. Program zmienia tylko **bieżącą** czułość i uprzedza, że mysz może jej nie zapamiętać.
- Odsłuchu Void i HS70 nie da się odczytać. Program pamięta ostatnią wartość do zamknięcia.
- Program nie ma polecenia, którym mógłby zapisać pliki w pamięci, uruchomić tryb aktualizacji, zresetować urządzenie albo zmienić parowanie. Pilnują tego testy listy dozwolonych poleceń.

## Kolory z programu

Bragi przyjmuje kolory tylko w trybie programu. Mysz lub klawiatura oddaje wtedy programowi przyciski DPI, profilu, klawisze G i część klawiszy multimedialnych, a NGineHub ich nie obsługuje. Dlatego:

- modele z bocznym panelem, klawiszami G, pokrętłem, warstwą Fn w małej obudowie i drugą parą przycisków nie dostają kolorów z programu,
- pozostałe modele świecą z programu tylko po wybraniu efektu na stronie urządzenia, a panel mówi, co przestanie działać,
- wspólne RGB obejmuje tylko urządzenia, które niczego nie tracą: podkładki, stojak i cztery klawiatury NXP.

Zwykłe klawisze oraz przyciski lewy, prawy, środkowy i boczne działają przez cały czas. Do trybu sprzętowego urządzenie wraca po oddaniu świateł, po błędzie i po zamknięciu programu. Jeśli program zostanie przerwany siłą, wystarczy odłączyć urządzenie.

Zmiana trybu przywraca czułość z profilu myszy, więc program odczytuje ją przed zmianą i ustawia ponownie. Co 10 sekund podtrzymuje też połączenie, bo bez tego urządzenie wraca do własnych efektów.

## iCUE i OpenRGB

Gdy działa `iCUE.exe` albo `Corsair.Service.exe`, program niczego nie wysyła i prosi o zamknięcie iCUE. Sam go nie zamyka. Jeśli iCUE uruchomi się podczas animacji, CorsNgine przerywa ją bez zmiany trybu, bo urządzenie należy już do iCUE.

OpenRGB uruchamiany przez NGineHub nie szuka urządzeń Corsaira. Osobno uruchomiony OpenRGB może nimi sterować, więc nie włączaj w nim tych samych urządzeń.

## Tylko rozpoznawane

| Model | Powód |
| --- | --- |
| DARK CORE RGB PRO `1B80`, `1B81` | źródła zamieniają miejscami kabel i odbiornik |
| DARK CORE RGB SE `1B4B`, K70 RGB PRO Optical `1BC6` | źródła nie zgadzają się co do protokołu |
| KATAR PRO V2, KATAR PRO Wireless, HARPOON V2, SLIPSTREAM V2 | tylko jedno źródło |
| Odbiorniki K57, K63 i K65 PLUS | nikt nie potwierdził ustawień klawiatur przez odbiornik |
| HS80 RGB USB | znany jest tylko opis diod |
| Lighting Node, Commander PRO, LS100, LT100, Obsidian 1000D, SPEC OMEGA | liczby podłączonych diod nie da się odczytać |

Chłodzeń, zasilaczy i Commander CORE program nie wykrywa, bo sterują pompami i wentylatorami. Pierwsza generacja klawiatur K70 i K95 nie rozmawia przez HID.

## Czego nie wiadomo

- Czy bieżąca czułość, odpytywanie, blokada klawisza Windows i uśpienie przetrwają odłączenie urządzenia Bragi.
- Jakie znaczenie ma włącznik odsłuchu w VIRTUOSO XT. Źródła podają odwrotne, więc panel go nie pokazuje.
- Która strefa HARPOON RGB PRO świeci. Źródła podają drugą i trzecią, więc obie dostają ten sam kolor.
- Czy myszy Bragi przyjmują czułość w trybie sprzętowym. Jeśli nie, panel zgłosi, że mysz nie potwierdziła zmiany.

## Źródła

Z tych projektów pochodzą fakty o protokołach. Kodu nie kopiowaliśmy.

- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), sterowniki CorsairPeripheral, CorsairPeripheralV2 i CorsairVoid.
- [ckb-next](https://github.com/ckb-next/ckb-next) i jego [opis protokołu NXP](https://github.com/ckb-next/corsair-protocol).
- [OpenLinkHub](https://github.com/jurkovic-nikola/OpenLinkHub).
- [HeadsetControl](https://github.com/Sapd/HeadsetControl), słuchawki Void, Virtuoso i Void V2.
- [Wtyczki SignalRGB](https://gitlab.com/signalrgb/signal-plugins), kolejność diod i właściwości Bragi.
- [m75tool](https://github.com/XPookachu/m75tool), długości raportów i zachowanie trybów na M75.

Testy uruchomisz poleceniem `cargo test --locked -p corsair --lib`.
