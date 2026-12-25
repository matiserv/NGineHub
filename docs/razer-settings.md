# RazeNGine — ustawienia myszy i klawiatur USB

W karcie urządzenia wybierz **Odczytaj z urządzenia**. Po potwierdzeniu odpowiedzi HID pojawią się ustawienia danego modelu. Ruch suwaka i wybór opcji zmieniają podgląd w panelu. Dopiero **Zastosuj** wysyła ustawienia do urządzenia. Panel ponownie odczytuje sprzęt, aby sprawdzić wynik.

**Wczytaj początkowe** przywraca w edytorze wartości z pierwszego poprawnego odczytu w tym panelu. Aby przywrócić je także na urządzeniu, wybierz **Zastosuj**. Po zamknięciu panelu kopia początkowych ustawień znika. Urządzenie może zapamiętać wprowadzone zmiany.

## Zakres

Panel ustawień HID obejmuje 166 identyfikatorów USB z [katalogu RazeNGine](../integrations/razer/src/catalog.rs). Są to 96 identyfikatorów z osobną regulacją czułości, dwa z edytorem profili Basilisk V3 Pro i 68 z trybem gry klawiatury. Wersje przewodowe i odbiorniki mają osobne wpisy. Rozpoznanie nazwy przez Windows nie wystarcza do włączenia zapisu. Na każdym egzemplarzu wymagany jest poprawny odczyt.

### Czułość i odpytywanie

Suwaki X i Y zaczynają się od 100 DPI z krokiem 100 DPI. Panel zachowuje także odczytane wartości pomiędzy krokami. Dla 94 identyfikatorów dostępne są częstotliwości 125, 500 i 1000 Hz, w tym dla siedmiu również 2000, 4000 i 8000 Hz. Wyższe częstotliwości mogą zwiększyć obciążenie komputera. Dopóki użytkownik nie zmieni ustawienia, integracja zachowuje bieżącą wartość.

Kolumny XY i Poziomy podają osobne identyfikatory transakcji w zapisie szesnastkowym. Kreska oznacza brak kontrolki. W tabeli identyfikator producenta to 1532.

| PID | Model | Maks. DPI | XY | Maks. Hz | Poziomy |
|---|---|---:|---|---:|---|
| 0024 | Mamba 2012 (kabel) | 6 400 | FF | 1000 | — |
| 0025 | Mamba 2012 (odbiornik) | 6 400 | FF | 1000 | — |
| 0032 | Ouroboros | 8 200 | FF | 1000 | — |
| 0034 | Taipan | 8 200 | FF | 1000 | — |
| 003E | Naga Epic Chroma | 8 200 | FF | 1000 | — |
| 0040 | Naga 2014 | 8 200 | FF | 1000 | — |
| 0043 | DeathAdder Chroma | 10 000 | FF | 1000 | — |
| 0044 | Mamba 2015 (kabel) | 16 000 | FF | 1000 | — |
| 0045 | Mamba 2015 (odbiornik) | 16 000 | FF | 1000 | — |
| 0046 | Mamba Tournament Edition | 16 000 | FF | — | — |
| 0048 | Orochi | 8 200 | FF | 1000 | — |
| 004C | Diamondback | 16 000 | FF | — | — |
| 004F | DeathAdder 2000 | 2 000 | FF | 1000 | — |
| 0050 | Naga Hex V2 | 16 000 | 3F | 1000 | — |
| 0053 | Naga Chroma | 16 000 | FF | 1000 | — |
| 0054 | DeathAdder 3500 | 3 500 | FF | 1000 | — |
| 0059 | Lancehead 2017 (kabel) | 16 000 | 3F | 1000 | FF |
| 005A | Lancehead 2017 (odbiornik) | 16 000 | 3F | 1000 | FF |
| 005B | Abyssus V2 | 5 000 | FF | 1000 | — |
| 005C | DeathAdder Elite | 16 000 | 3F | 1000 | — |
| 005E | Abyssus 2000 | 2 000 | FF | 1000 | — |
| 0060 | Lancehead Tournament Edition | 16 000 | 3F | 1000 | FF |
| 0062 | Atheris | 7 200 | 1F | 1000 | FF |
| 0064 | Basilisk | 16 000 | 3F | 1000 | — |
| 0065 | Basilisk Essential | 6 400 | 3F | 1000 | FF |
| 0067 | Naga Trinity | 16 000 | FF | 1000 | — |
| 006A | Abyssus Elite D.Va Edition | 7 200 | FF | 1000 | — |
| 006B | Abyssus Essential | 7 200 | FF | 1000 | — |
| 006C | Mamba Elite | 16 000 | 1F | 1000 | — |
| 006E | DeathAdder Essential | 6 400 | FF | 1000 | — |
| 006F | Lancehead 2019 (odbiornik) | 16 000 | 3F | 1000 | FF |
| 0070 | Lancehead 2019 (kabel) | 16 000 | 3F | 1000 | FF |
| 0071 | DeathAdder Essential White Edition | 6 400 | FF | 1000 | — |
| 0072 | Mamba 2018 (odbiornik) | 16 000 | 3F | 1000 | — |
| 0073 | Mamba 2018 (kabel) | 16 000 | 3F | 1000 | — |
| 0077 | Pro Click | 16 000 | 1F | 1000 | 1F |
| 0078 | Viper | 16 000 | FF | 1000 | FF |
| 007A | Viper Ultimate (kabel) | 20 000 | FF | 1000 | FF |
| 007B | Viper Ultimate (odbiornik) | 20 000 | FF | 1000 | FF |
| 007C | DeathAdder V2 Pro (kabel) | 20 000 | 3F | 1000 | FF |
| 007D | DeathAdder V2 Pro (odbiornik) | 20 000 | 3F | 1000 | FF |
| 0080 | Pro Click | 16 000 | 1F | 1000 | 1F |
| 0083 | Basilisk X HyperSpeed | 16 000 | FF | 1000 | FF |
| 0084 | DeathAdder V2 | 20 000 | 3F | 1000 | — |
| 0085 | Basilisk V2 | 20 000 | 1F | 1000 | — |
| 0086 | Basilisk Ultimate (kabel) | 20 000 | 1F | 1000 | — |
| 0088 | Basilisk Ultimate (odbiornik) | 20 000 | 1F | 1000 | — |
| 008A | Viper Mini | 8 500 | FF | 1000 | FF |
| 008C | DeathAdder V2 Mini | 8 500 | 3F | 1000 | FF |
| 008D | Naga Left Handed | 20 000 | 1F | 1000 | — |
| 008F | Naga Pro (kabel) | 20 000 | 1F | 1000 | 1F |
| 0090 | Naga Pro (odbiornik) | 20 000 | 1F | 1000 | 1F |
| 0091 | Viper 8kHz | 20 000 | FF | 8000 | FF |
| 0094 | Orochi V2 | 18 000 | 1F | 1000 | 1F |
| 0096 | Naga X | 18 000 | 1F | 1000 | FF |
| 0098 | DeathAdder Essential V2 | 6 400 | FF | 1000 | — |
| 0099 | Basilisk V3 | 26 000 | 1F | 1000 | FF |
| 009A | Pro Click Mini | 12 000 | 1F | 1000 | 1F |
| 009C | DeathAdder V2 X HyperSpeed | 14 000 | 1F | 1000 | 1F |
| 009E | Viper Mini Signature Edition | 30 000 | 1F | 1000 | 1F |
| 009F | Viper Mini Signature Edition | 30 000 | 1F | 8000 | 1F |
| 00A1 | DeathAdder V2 Lite | 8 500 | 1F | 1000 | FF |
| 00A3 | Cobra | 8 500 | FF | 1000 | FF |
| 00A5 | Viper V2 Pro | 30 000 | 1F | 1000 | 1F |
| 00A6 | Viper V2 Pro | 30 000 | 1F | 1000 | 1F |
| 00A7 | Naga Pro V2 (kabel) | 30 000 | 1F | 1000 | 1F |
| 00A8 | Naga Pro V2 (odbiornik) | 30 000 | 1F | 1000 | 1F |
| 00AF | Cobra Pro (kabel) | 30 000 | 1F | 1000 | 1F |
| 00B0 | Cobra Pro (odbiornik) | 30 000 | 1F | 1000 | 1F |
| 00B2 | DeathAdder V3 | 30 000 | 1F | 8000 | 1F |
| 00B4 | Naga V2 HyperSpeed | 30 000 | 1F | 1000 | 1F |
| 00B6 | DeathAdder V3 Pro | 30 000 | 1F | 1000 | 1F |
| 00B7 | DeathAdder V3 Pro | 30 000 | 1F | 1000 | 1F |
| 00B8 | Viper V3 HyperSpeed | 30 000 | 1F | 1000 | 1F |
| 00B9 | Basilisk V3 X HyperSpeed | 18 000 | 1F | 1000 | 1F |
| 00BE | DeathAdder V4 Pro | 45 000 | 1F | 8000 | 1F |
| 00BF | DeathAdder V4 Pro | 45 000 | 1F | 8000 | 1F |
| 00C0 | Viper V3 Pro | 35 000 | 1F | 1000 | 1F |
| 00C1 | Viper V3 Pro | 35 000 | 1F | 8000 | 1F |
| 00C2 | DeathAdder V3 Pro | 30 000 | 1F | 1000 | 1F |
| 00C3 | DeathAdder V3 Pro | 30 000 | 1F | 8000 | 1F |
| 00C4 | DeathAdder V3 HyperSpeed | 26 000 | 1F | 1000 | 1F |
| 00C5 | DeathAdder V3 HyperSpeed | 26 000 | 1F | 1000 | 1F |
| 00C7 | Pro Click V2 Vertical Edition | 30 000 | 1F | 1000 | 1F |
| 00C8 | Pro Click V2 Vertical Edition | 30 000 | 1F | 1000 | 1F |
| 00CB | Basilisk V3 35K | 35 000 | 1F | 1000 | 1F |
| 00CC | Basilisk V3 Pro 35K (kabel) | 35 000 | 1F | 1000 | 1F |
| 00CD | Basilisk V3 Pro 35K (odbiornik) | 35 000 | 1F | 1000 | 1F |
| 00D0 | Pro Click V2 | 30 000 | 1F | 1000 | 1F |
| 00D1 | Pro Click V2 | 30 000 | 1F | 1000 | 1F |
| 00D3 | Basilisk Mobile | 18 000 | 1F | 1000 | 1F |
| 00D4 | Basilisk Mobile | 18 000 | 1F | 1000 | 1F |
| 00D6 | Basilisk V3 Pro 35K Phantom Green (kabel) | 35 000 | 1F | 1000 | 1F |
| 00D7 | Basilisk V3 Pro 35K Phantom Green (odbiornik) | 35 000 | 1F | 1000 | 1F |
| 00E7 | Naga Pro V3 (kabel) | 50 000 | 1F | 1000 | 1F |
| 00E8 | Naga Pro V3 (odbiornik) | 50 000 | 1F | 1000 | 1F |

Identyfikatory i zakresy wynikają z [tabeli urządzeń OpenRazer](https://github.com/openrazer/openrazer/blob/master/driver/razermouse_driver.h) oraz [deklaracji funkcji i maksymalnej czułości poszczególnych modeli](https://github.com/openrazer/openrazer/blob/master/daemon/openrazer_daemon/hardware/mouse.py). Dla DeathAdder V3 Pro przyjęto niższy limit [30 000 DPI ze specyfikacji Razer](https://mysupport.razer.com/app/answers/detail/a_id/20273). Dla Naga V3 Pro wykorzystano [raporty z odbiornika](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md#L992-L1017) i [oddzielne pomiary przewodowe](https://github.com/gh123man/OpenSnek/blob/main/captures/usb/2026-10-18-naga-v3-pro-wired/README.md).

### Poziomy DPI

Dla 62 PID z tabeli dostępna jest osobna karta **Poziomy DPI**. Wybierz **Odczytaj z urządzenia** w tej karcie. Edytor zachowuje liczbę poziomów od 1 do 5, ich identyfikatory oraz bieżący poziom. Zapis dotyczy tabeli w pamięci 01, która na myszach wieloprofilowych może odpowiadać pierwszemu profilowi. Po zmianie czułości lub przełączeniu profilu odczytaj wartości ponownie. Niepełna, niejednoznaczna tabela, niezerowe dane poza nią lub zmiana układu w trakcie edycji blokują zapis.

Dla tych myszy [sterownik OpenRazer określa transakcje oddzielnie dla tabel DPI](https://github.com/openrazer/openrazer/blob/master/driver/razermouse_driver.c#L2980-L3252). [Format poleceń](https://github.com/openrazer/openrazer/blob/master/driver/razerchromacommon.c#L1185-L1225) obejmuje 38 bajtów. W każdej pozycji przechowywane są numer, wartości X i Y oraz dwa bajty zarezerwowane. Dwa dodatkowe PID Basilisk V3 Pro mają osobny edytor aktywnego profilu, opisany poniżej.

### Tryb gry klawiatury

Oznaczenie MI to numer interfejsu USB. Model po numerze PID można znaleźć w [katalogu](../integrations/razer/src/catalog.rs). Listę ograniczono do modeli o zgodnym [zestawie funkcji klawiatur](https://github.com/openrazer/openrazer/blob/master/daemon/openrazer_daemon/hardware/keyboards.py) i [identyfikatorach urządzeń](https://github.com/openrazer/openrazer/blob/master/driver/razerkbd_driver.h).

| MI | Czas oczekiwania | PID USB dla VID 1532 |
|---|---|---|
| 01 | 1 ms | 010D, 010E, 0118, 011A, 011B, 011C, 0202, 0203, 0204, 0209, 0211, 0214, 0216, 0217, 021A, 021E, 021F, 0221, 0226, 0227, 0228, 022A, 022B, 022C, 0235, 0237, 023F, 0241, 025E, 0294, 02A2 |
| 02 | 1 ms | 010F, 0243, 0257, 025A, 025D, 0269, 028F, 0293, 02A1, 02A3, 0A24 |
| 02 | 5 ms | 025C, 0290, 0296, 02D2, 02D5 |
| 03 | 1 ms | 024E, 0258, 0266, 026B, 026C, 0282, 0287, 028D, 0292, 0295, 0298, 02A5, 02A6, 02A7, 02B0, 02B9, 02CF, 02D4, 02D7 |
| 03 | 5 ms | 0271, 02BA |

Przełącznik steruje sprzętowym stanem trybu gry, odczytywanym przez polecenie diody Game. Zachowanie klawiszy po włączeniu zależy od firmware klawiatury.

### Dodatkowe przyciski myszy

Wybierz przycisk fizyczny w karcie **Dodatkowe przyciski myszy**, odczytaj przypisanie, wybierz nową funkcję i użyj **Zastosuj**. Karta odpytuje tylko ten przycisk. **Wczytaj początkowe** przywraca w edytorze pierwsze odczytane przypisanie danego przycisku w tym profilu. Odczytane makra i nieznane bloki są chronione przed nadpisaniem. Przycisk lewy, prawy i przełącznik profilu pozostają poza edytorem.

| Model i PID | Dostępne przyciski | Miejsce zapisu |
|---|---|---|
| Basilisk V3 Pro 00AA, 00AB | Kliknięcie rolką, łopatka DPI, przechylenie w lewo i prawo, górny przycisk DPI. Dwa boczne przyciski są w karcie pamięci | Aktywny profil 1–5 |
| Basilisk V3 X HyperSpeed 00B9 | Kliknięcie rolką, oba boczne przyciski, Hypershift i górny przycisk DPI | Pamięć 01 |
| Basilisk V3 35K 00CB | Łopatka DPI | Pamięć 01 |
| Naga V2 Pro 00A8, odbiornik | Tylny przycisk boczny, przechylenie w lewo, przycisk 1 na panelu 12 oraz przyciski 4 i 6 na panelu 6 | Profil 1, gdy jest aktywny |
| Naga V3 Pro 00E8, odbiornik | Kliknięcie rolką, dwa przyciski boczne, obydwa przechylenia i przyciski paneli 6 oraz 12 | Profil 1, gdy jest aktywny |

Przed użyciem paneli Naga przełącz mysz na pierwszy profil. Wybierz numer na panelu, który chcesz skonfigurować. Aplikacja nie wykrywa zamontowanej płytki. Dla Basilisk V3 X odróżnia odpowiedzi o długości 9 i 10 bajtów, a dla pozostałych wymaga 10 bajtów. Przy innych układach warstwy Hypershift zapis jest wstrzymany. Przyciski wymagają dokładnego potwierdzenia zapisu oraz zgodnego odczytu. Nie wysyłamy drugiej kopii do warstwy tymczasowej. Zależnie od firmware zmianę można zauważyć dopiero po przełączeniu profilu.

Dane pochodzą z [pomiarów gniazd i warstw przypisań Basilisk](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md#L179-L260), [prób zmiany i przywracania Naga V2 Pro](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md#L918-L943) i [odczytów oraz prób powtórnego zapisu na Naga V3 Pro](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md#L992-L1017). W przypadku V3 Pro pominięto gniazdo 6A, które po kilku próbach potrafiło przestać odpowiadać.

### Własny klawisz lub skrót w pamięci myszy

W **Dodatkowych przyciskach myszy** oraz w sekcjach bocznych przycisków **Pamięci myszy** na Basilisk V3 Pro dostępny jest ten sam edytor. Wybierz przycisk i odczytaj jego ustawienie. Z listy **Klawisz lub skrót** wybierz jedną z 104 pozycji. Następnie możesz włączyć dowolną kombinację lewego i prawego Ctrl, Shift, Alt i Win. Zobaczysz pełny skrót przed użyciem **Zastosuj**. Lewy i prawy modyfikator mają osobne przełączniki. Wyłączenie wszystkich pozostawia pojedynczy klawisz.

Na początku listy są F13–F24, np. dla 12 przycisków panelu Naga. Jeśli przypiszesz F13 do jednego z nich, program docelowy musi przyjmować F13. Dostępne są również F1–F12, litery, cyfry, znaki, nawigacja i blok numeryczny. Układ systemowy wpływa na znaki. Mysz przechowuje kod pozycji HID. Odczyt potwierdza zapis bloku w pamięci. Skutek naciśnięcia zależy od firmware, systemu i aplikacji.

[Format skrótów z raportów Razer](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md#L223-L263) zawiera klasę 02, długość 02, maskę ośmiu modyfikatorów, kod klawisza i trzy zera. Przykład Ctrl+Shift+T ma maskę 03 i klawisz 17, zgodnie z [pomiarem na Basilisk V3 Pro](https://github.com/kev-landry/basilisk-configurator/blob/main/docs/protocol.md#L69-L72). F13–F24 odpowiadają kodom 68–73 ze [specyfikacji USB HID Keyboard/Keypad](https://usb.org/sites/default/files/hut1_3_0.pdf#page=92). [Test użytkownika Naga V3 Pro z odbiornikiem 00E8](https://github.com/A1mAssist/OpenSynapse/issues/55) potwierdził działanie tych klawiszy w innym narzędziu.

Edytor zachowuje krótsze fabryczne bloki cyfr i znaków na bocznych panelach Naga. **Wczytaj początkowe** przywraca oryginalny format co do bajtu. Nierozpoznane kody, samodzielne modyfikatory, turbo, makra oraz bloki z dodatkowymi danymi pozostają chronione przed nadpisaniem. Zmiana wymaga ponownego odczytu tego samego przycisku w tym samym profilu. Po zapisie porównujemy cały blok z odczytem kontrolnym.

## Pamięć myszy Basilisk V3 Pro

Panel **Pamięć myszy** jest dostępny dla połączenia przewodowego `1532:00AA` i odbiornika HyperSpeed `1532:00AB`. Po odczycie widoczny jest numer aktywnego profilu. Zmiany dotyczą ustawień przechowywanych przez mysz. Po zamknięciu huba mogą nadal działać.

1. Wybierz **Profil**. Lista zawiera wyłącznie profile zgłoszone jako zajęte, np. 1 i 3. Zaznacz numer i wybierz **Zastosuj**. Po przełączeniu panel odczyta nowe przypisania i poziomy czułości.
2. Wybierz **Tylny przycisk boczny** lub **Przedni przycisk boczny**. Dostępne są nawigacja wstecz i dalej, środkowy przycisk, przewijanie, Ctrl+C i Ctrl+V oraz cykliczna zmiana DPI lub profilu. Wybierz funkcję i użyj **Zastosuj**. Zapis dotyczy jednego przycisku w zwykłej warstwie. Warstwa Hypershift, przyciski główne, makra i nierozpoznane funkcje są chronione przed nadpisaniem.
3. W **Poziomach DPI** ustaw osobno czułość X i Y dla pięciu poziomów. **Zastosuj** zapisuje całą tabelę. Zmiana aktywnego poziomu może natychmiast wpłynąć na ruch kursora. Edycja wymaga pięciu poprawnych wierszy. Mysz zachowuje identyfikatory poziomów i wybór aktywnego wiersza.

Przejście do innej sekcji odrzuca niezastosowane zmiany. **Wczytaj początkowe** przywraca w edytorze pierwsze odczytane wartości wybranej sekcji osobno dla każdego profilu. W sekcji **Profil** wskazuje profil aktywny przy pierwszym odczycie. Utworzenie i usunięcie profilu, zapis metadanych oraz sterowanie przez Bluetooth są poza zakresem tego panelu.

| Operacja w pamięci, transakcja 1F | Odczyt | Zmiana | Kontrola |
|---|---|---|---|
| Liczba i lista przypisanych profili | 05/80 i 05/81 | — | Pojemność 5, od 1 do 5 różnych zajętych numerów |
| Aktywny profil | 05/84 | 05/04 | Echo numeru w odpowiedzi i ponowny odczyt profilu wraz z jego zawartością |
| Tylny i przedni przycisk | 02/8C | 02/0C | Numer profilu, przycisk 04 lub 05, warstwa 00, 7 bajtów przypisania |
| Pięć poziomów DPI | 04/86 | 04/06 | 38 bajtów danych, pełna tabela, niezmienione identyfikatory i zakres 100–30 000 DPI |

Pole długości w odpowiedziach klasy 05 może pozostać zerem mimo danych w argumentach. Sprawdzamy zawartość raportu i zgodność aktywnego profilu z listą. Polecenia zmiany nigdy nie trafiają do profilu 0 ani do pustych miejsc. Każdy zapis poprzedza ponowny odczyt stanu, kończący się sprawdzeniem aktywnego profilu. Drugi odczyt po zapisie potwierdza wynik. W razie równoczesnej zmiany przyciskiem na spodzie myszy lub przez inny program ponownie odczytaj stan.

Źródłami pól raportów są [specyfikacja pamięci profili OpenSnek](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROFILE_CRUD_SPEC.md#storage-model), [pomiary aktywnego profilu](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md#L566-L604), [format tabeli DPI i wyniki prób na V3 Pro](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md#L340-L375) oraz [opis kolekcji HID i przypisań przycisków sprawdzonych w Windows na odbiorniku 00AB](https://github.com/kev-landry/basilisk-configurator/blob/main/docs/protocol.md#button-slots-arg1). Zakres czułości wynika z [deklaracji OpenRazer dla wersji 00AA i 00AB](https://github.com/openrazer/openrazer/blob/master/daemon/openrazer_daemon/hardware/mouse.py#L1551-L1591). To publiczne obserwacje protokołu, Razer nie gwarantuje zgodności kolejnych wersji firmware.

Model Basilisk V3 35K `00CB` ma oddzielną ścieżkę czułości i częstotliwości. Udokumentowano [odczyt i zapis czułości 00/01](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md#L322-L326) oraz [zakresy 35K](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md#L829-L838). Panel pamięci 00AA/00AB pozostaje ograniczony do tych dwóch identyfikatorów.

## Jak działa połączenie

RazeNGine rozróżnia egzemplarze za pomocą pełnego identyfikatora fizycznego węzła USB. Na karcie widnieje skrót. Przy każdym odczycie i zastosowaniu zmian integracja ponownie sprawdza model, kolekcję HID i zgodność identyfikatora z otwartym uchwytem. Przy braku jednoznacznego dopasowania odmawia wysłania polecenia.

Interfejs i parę strona/użycie ustalono na podstawie [detektorów OpenRGB 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/RazerController/RazerControllerDetect.cpp), [sterownika klawiatur](https://github.com/openrazer/openrazer/blob/master/driver/razerkbd_driver.c#L326-L397) i [sterownika myszy](https://github.com/openrazer/openrazer/blob/master/driver/razermouse_driver.c#L29-L114).

- Gdy dla danego polecenia znany jest tylko numer MI, integracja wymaga dokładnie jednej kolekcji HID na tym interfejsie. W szczególności do trybu gry części starszych klawiatur służy MI 01, mimo że podświetleniem steruje się przez inny interfejs. Panel może odmówić połączenia, jeśli system udostępnia wiele kolekcji na jednym MI.
- Myszy najczęściej korzystają z MI 00. Basilisk V3, Basilisk V3 35K i Naga X wymagają MI 03. Dla Naga V3 Pro detektor wskazuje parę strona/użycie 01/03. Na pozostałych modelach z potwierdzoną kolekcją wymagane jest 01/02 na MI 00 lub 0C/01 na MI 03.
- Klawiatury ze znaną kolekcją na MI 02 wymagają 01/02. Na MI 03 typowe jest 0C/01. BlackWidow V4 75% wymaga 01/00. BlackWidow V4 i V4 Pro mogą zgłaszać 01/00 lub 0C/01 zależnie od wersji firmware.

Warstwa HID korzysta ze wspólnego transportu NGineHub. Ustawienia działają niezależnie od serwera RGB. Każde żądanie to raport Feature nr 0 z 90 bajtami danych. Po wysłaniu integracja czeka od 1 do 400 ms zależnie od modelu, poza wątkiem interfejsu. Czasy uwzględniają [opóźnienia poszczególnych modeli](https://github.com/openrazer/openrazer/blob/master/driver/razermouse_driver.h#L134-L137) oraz [pomiar 35 ms dla Basilisk V3 Pro](https://github.com/kev-landry/basilisk-configurator/blob/main/docs/protocol.md#transport). Dla Naga V3 Pro również stosujemy ostrożnie 35 ms. Wymagane są poprawna długość, status sukcesu, zgodne pola nagłówka i suma kontrolna. Format raportu opisuje [warstwa transportowa OpenRazer](https://github.com/openrazer/openrazer/blob/master/driver/razercommon.c#L58-L131).

Dla standardowego odpytywania Mamba 2015 ma transakcje FF przy odczycie i 3F przy zmianie, Mamba Elite FF w obu kierunkach, Basilisk Ultimate FF przy odczycie i 1F przy zmianie. Pozostałe standardowe modele używają transakcji XY. Rozszerzony format stosujemy dla 0091, 009E, 009F, 00B2, 00BE, 00BF, 00C1 i 00C3. Pierwsza zmiana wymaga odczytu przed zapisem do pamięci. Przy ostatnim poleceniu 0091 i 00C3 używają transakcji FF. Pozostałe operacje mają transakcję 1F. Szczegóły podano w [procedurach odpytywania OpenRazer](https://github.com/openrazer/openrazer/blob/master/driver/razermouse_driver.c#L1818-L2209) i [tabeli dzielników](https://github.com/openrazer/openrazer/blob/master/driver/razerchromacommon.c#L1050-L1096).

| Ustawienie | Transakcja | Klasa | Odczyt | Zmiana | Dane |
|---|---|---|---|---|---|
| DPI | według tabeli myszy | 04 | 85 | 05 | 7 bajtów, X i Y w kolejności od starszego bajtu |
| Częstotliwość standardowa | według opisu | 00 | 85 | 05 | 1 bajt, dzielnik 1, 2 lub 8 |
| Częstotliwość rozszerzona | według opisu | 00 | C0 | 40 | Wybór 00 i 01, dzielnik 1, 2, 4, 8, 16 lub 64 |
| Poziomy DPI | według tabeli myszy | 04 | 86 | 06 | 38 bajtów, pamięć 01, aktywny poziom, liczba pozycji i pięć pól po 7 bajtów |
| Tryb gry 026B i 026C | 1F | 03 | 80 | 00 | 3 bajty, wybór pamięci 00, identyfikator 08, stan 0 albo 1 |
| Tryb gry pozostałych klawiatur z tabeli | FF | 03 | 80 | 00 | 3 bajty, wybór pamięci 01, identyfikator 08, stan 0 albo 1 |

Wartości w kolumnach transakcji i poleceń są szesnastkowe. Dobór transakcji i danych został sprawdzony z obsługą [myszy](https://github.com/openrazer/openrazer/blob/master/driver/razermouse_driver.c#L1818-L2775), [klawiatur](https://github.com/openrazer/openrazer/blob/master/driver/razerkbd_driver.c#L898-L1095) oraz [formatami poleceń](https://github.com/openrazer/openrazer/blob/master/driver/razerchromacommon.c). Dla DPI bajt wyboru pamięci ma wartość 0 przy odczycie i 1 przy zmianie, zgodnie z rzeczywistą zawartością raportu w funkcji `razer_chroma_misc_set_dpi_xy`.

## Błędy i weryfikacja

Jeżeli ustawienia zmieniły się od odczytu, panel zatrzymuje zapis. Potwierdzenie zapisu (ACK) może mieć zerową długość danych. Wciąż musi mieć poprawny pełny raport i status 02. Każdy zapis wymaga osobnego odczytu wartości. Po zmianie DPI panel sprawdza obie osie oraz dotychczasową częstotliwość przed wysłaniem kolejnego polecenia. W razie braku potwierdzenia nie ponawia wysyłki. Część zmian może być już aktywna. Wstrzymaj synchronizację RGB, zamknij Synapse i ponownie odczytaj stan.

[Testy z wirtualnym urządzeniem](../integrations/razer/src/settings/protocol/tests.rs) sprawdzają zawartość raportów, przywracanie ustawień, błędne odpowiedzi, równoczesną zmianę stanu i przerwanie operacji po braku potwierdzenia. [Testy pamięci](../integrations/razer/src/settings/protocol/memory/tests.rs) obejmują między innymi puste miejsca, zmianę profilu, ochronę makr, nieciągłe identyfikatory poziomów i fałszywe potwierdzenia. [Test doboru egzemplarza](../integrations/razer/src/settings/usb.rs) rozróżnia także wersje przewodowe i odbiorniki. Działanie na fizycznych egzemplarzach wymaga jeszcze weryfikacji.
