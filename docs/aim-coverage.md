# AimNGine – pokrycie myszy w 0.4.3

Punktem odniesienia jest `36a75a2` (0.4.2). Cztery wpisy Endgame Gear z listy luk mają teraz sterownik. Pozostałe rozszerzenia obejmują również nowe połączenia, modele i funkcje już wcześniej obsługiwanych urządzeń. Liczba PID nie odpowiada liczbie różnych myszy. Wspólny odbiornik może rozmawiać z kilkoma modelami, a jedna mysz może mieć osobne numery dla kabla i radia.

**W tej iteracji nie wykonywaliśmy testów sprzętowych.** Wyniki dotyczą implementacji w Rust i symulacji. Informacje z [dokumentacji OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol/tree/main/docs) oraz [opisu OT](https://github.com/Janlhin/Endgame_Gear_Web_Configurator/blob/main/re/FAMILY4_NOTES.md) służyły jako opis protokołów. NGineHub nie dołącza kodu, tabel ani testów tych projektów. Dokładne identyfikatory i warianty połączeń są w [katalogu](../integrations/aim/src/catalog.rs), szczegóły w [opisie protokołów](review-aim.md).

## Konfiguracja sprzętu

| Rodzina | Co obsługuje sterownik | Granica obsługi |
| --- | --- | --- |
| Endgame Gear XM1r, OP1 RGB, OP1 | OT przez `FFA1`, odczyt aktywnego profilu, zmiany osi CPI, odpytywania, LOD i filtrów | Bez przełączania banków, zapisu LED i przycisków. OT nadal wymaga potwierdzenia na urządzeniu. |
| EL1, OP1 / XM2 8K, OP1w / XM2w 4K, we | EL1 ma własne pięć poziomów LOD, 1–40 000 CPI, osie, kąt i wygładzanie. 8K v2 ma krok 10 CPI. 4K zabezpiecza zmianę liczby stopni i weryfikuje model za `1970`. | Zmiana odpytywania 4K przez odbiornik. Odmiany XM2w wymagają potwierdzenia. Warianty we pozostają na CompX. |
| Pulsar Pro, ZywOo The Chosen X | Profile, DPI, polling, LOD, funkcje sensora, koło, czas uśpienia, debounce, wskaźniki i bateria | Osobne zakończenie zapisu dla radia. Zakres zależy od odpowiedzi urządzenia. |
| Glorious Model I | Trzy profile, DPI X/Y, kolory, aktywny poziom, polling, LOD, debounce, podświetlenie | Wymagane oba właściwe rozmiary raportów A0 i A1. |
| Glorious Classic i CORE2 | O/O−/D/D− Wireless, Pro, Series One/2, odmiany O 2 i D 2. DPI i polling, wybrane sterowanie LED i sensorem | Część pól ma tylko zapis. Wartości zapamiętane w sesji są oznaczone. Brak zapisu LOD w CORE2. |
| Zaopin, VXE, ATK | Z1 Pro (7/1) na F524/F526. VXE R1 SE+ z osobnym kodowaniem. Wybrane X1, F1 i A9 z weryfikacją modelu. | F527 pozostaje bez Z1 Pro. Odmienny zapis DPI w SE i PAW3950. |
| Scyrox, Attack Shark, Hator | V6, V8, V8S, RS3 Ultra, Quasar 3 Ultra. Ustawienia sensora i DPI, polling, debounce i uśpienie zależnie od modelu | Przy wspólnym F515/F517 wymagana nazwa i identyfikacja myszy. Bez mapowania przycisków. |
| Redragon M933-ULT | Odbiornik FB35 sprawdza CID 17 i MID 2F (hex). Kabel FB36 wymaga nazwy produktu i pomija nieobsługiwane zapytanie 01. Pięć stopni OM76, 10–45 000 DPI, polling 1 kHz kablem lub do 8 kHz radiowo, filtry, LOD, tryb wydajności, uśpienie i bateria | Bez zapisu kodu LOD 03 o nieznanej wysokości, zmiany liczby stopni, przycisków i kolorów. [Pomiary referencyjne](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/docs/redragon-m933-ult.md). |
| Redragon M612, M724, M901, M908, M808 | Holtek, pięć profili, polling i wybór poziomu, część nastaw DPI, LOD w M724 i M901 | Pomijane nieznane kody DPI. |
| Lamzu i rodzina XVI | LunaFury LUNA33 i TYPE33, CRDRAKO KO-ONE, Vancer Akitsu, Unius Black Lotus, Attack Shark R5 Ultra, R6 i R8, MCHOSE A5 Pro Max gen. 1, Hitscan Hyperlight X/N | Sterownik korzysta z wariantu danego modelu. Identyfikacja za odbiornikiem współdzielonym wymaga danych sparowanego urządzenia. |
| GearHub i RY6601 | AJAZZ AJ159 Apex i AJ179 Pro, Lingbao M5 Pro, Attack Shark R2, R3 i X3 Pro oraz Xinmeng M3. Identyfikacja 8F, DPI, kolory, polling i opcje sensora | Osobne ścieżki kabla, odbiornika i BT. Dostęp BT zależy od udostępnionych kolekcji. Zapisany polling nie mierzy szybkości BT. |
| A4Tech Bloody R36 Ultra, 8BitDo Retro R8, HECATE G3M Pro | R36 Ultra tymczasowe CPI i polling. R8 wybór poziomu, DPI, polling i LOD. G3M Pro ustawienia profilu i bateria | R36 i R8 bez odczytu baterii. HECATE wymaga obsługiwanego sensora. |
| VAXEE E1 Wireless | Kabel i odbiornik VXD02. Weryfikacja sparowanego PID 1010, odczyt baterii i ładowania, edycja czterech stopni DPI i wybór aktywnego, odpytywanie | Edytor wymaga czterech włączonych stopni. Bez zmian profili, trybu śledzenia i przycisków. [Opis E1](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/docs/vaxee-testing.md). |

## Odczyt i odpytywanie

Te myszy nie mają edytora DPI. Które z nich pozwalają zmienić odpytywanie, podaje [osobna tabela](review-aim.md#polling-rate-on-mice-without-an-editor).

| Rodzina | Dostępne informacje i ograniczenia |
| --- | --- |
| Delux M800 Pro, M600 Pro, Attack Shark X11 | M800 Pro wymaga nazwy XCTECH i sygnatury M802. M600 Pro i X11 korzystają z pasywnego raportu odbiornika. Kabel M600 Pro pozostaje tylko wykrywany. |
| Redragon M690 Pro, M719RGB Pro, M991/M913 | Bateria lub stan ładowania zależnie od połączenia oraz odpytywanie. Zmiana w M690 Pro i M719RGB Pro, sam odczyt w M991/M913. |
| VGN Dragonfly F2 Master+, Fantech Helios II Pro, G-Wolves | Odczyt baterii z odpowiedzi na raport 08. G-Wolves HTX Ultra, HTS Plus i Plus Pro oraz wspólny odbiornik 3854. Brak rozpoznania konkretnego modelu za 3854. Nie obejmuje innych rodzin G-Wolves ani Fantech Yari. |
| Angry Miao Infinity .100 | Odrębna ścieżka identyfikowana po nazwie. Kabel przez ID 2222, radio przez F7, Bluetooth przez 77. Odczyt baterii myszy. Pomijamy zapasowy akumulator i ustawienia stacji. .97 i .100R2 używają odrębnego protokołu RACE, poza zakresem sterownika. |
| Finalmouse UltralightX i Starlight X | Odbiorniki oraz kabel SLX. Poziom tylko z raportowanego procentu, osobno napięcie, DPI i polling, jeśli dotrą. Bez przeliczania napięcia na procenty, kalibracji lub zapisu. SLX opiera się na niepotwierdzonym sprzętowo wariancie. |
| Keychron M1, M2, M2 Mini, M3, M3 Mini, M5 8K, M6 i M6 8K | Dla 1K odczyt baterii w raporcie 51 po sprawdzeniu VID/PID. Wariant FFC1 odczytuje też bieżący poziom DPI i odpytywanie. Link-KM D029 wymaga pojedynczej aktywnej M6 D060. |
| WLMouse Beast X, Beast Max i Beast Mini | Bateria i odczyt odpytywania przez 64-bajtowy kanał urządzenia. Pomijamy interfejs LCD i A887, który wymaga innego protokołu. |
| Incott G23 V2 Pro, Rapoo VT2 i VT2 Max, Darmoshark M5 V2, Ninjutso Sora V1 | Bateria po odpowiedzi właściwej kolekcji i odpytywanie. Rapoo i Incott mogą nie dostarczyć raportu w krótkim oknie odczytu. VT2 Max wymaga potwierdzenia. M5 V2 ograniczony do odbiornika 8KPL. |

## Sama bateria

Po wydaniu 0.4.3 doszły słuchawki, klawiatury i kolejne myszy, z których AimNGine czyta wyłącznie baterię: między innymi Audeze Maxwell, JBL Quantum, Jabra, EPOS H3PRO Hybrid, Sony INZONE, CHERRY, ATK A87 Ultra, MCHOSE, starsze VAXEE i ZOWIE EC-CW. Rodziny, źródła i modele pominięte razem z powodem są w [opisie protokołów](review-aim.md#battery-only-devices).

## Oddzielne integracje

HyperX Haste 2 Wireless i S Wireless pozostają w [HyperNGine](../integrations/hyper/src/models.rs) z rozróżnieniem kabla i dongla. [ASUS](../integrations/asus/src/catalog/mice.rs) ma Harpe Ace Mini 1B63 i identyfikator radiowy 1B65 dla Omni 1ACE. [ROCCAT](../integrations/roccat/src/catalog.rs) ma własne sterowniki Kone XP i Kone Pro Air. Podobnie Logitech HID++, Razer, SteelSeries, Corsair i Cooler Master obsługują własne urządzenia. AimNGine nie otwiera drugiej sesji dla tych integracji. Ich status należy sprawdzać oddzielnie w [zestawieniu urządzeń](../checked.md).
