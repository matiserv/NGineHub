# AsuNgine na Windows

AsuNgine odczytuje i zmienia ustawienia myszy, klawiatur i słuchawek ASUS, ROG i TUF Gaming. Podzespoły i akcesoria podświetla przez prywatną sesję OpenRGB.

Działanie peryferiów sprawdziliśmy tylko na urządzeniach udawanych w testach. Nie mieliśmy żadnego fizycznego egzemplarza.

## Peryferia

| Rodzaj | Z ustawieniami | Tylko rozpoznawane | Gdzie zostają zmiany |
| --- | ---: | ---: | --- |
| Myszy | 54 | 5 | w pamięci myszy, w aktywnym profilu |
| Klawiatury | 43 | 8 | w pamięci klawiatury, w aktywnym profilu |
| Słuchawki | 8 | 7 | do odłączenia zasilania |
| Soundbar Gjallar | 1 | 0 | do odłączenia zasilania |

Nazwy i numery USB są w katalogu [myszy](../integrations/asus/src/catalog/mice.rs), [klawiatur](../integrations/asus/src/catalog/keyboards.rs) i [słuchawek](../integrations/asus/src/catalog/headsets.rs). Wszystkie rozmawiają podobnie, co opisuje [link.rs](../integrations/asus/src/protocols/link.rs).

### Myszy

Zależnie od modelu ustawisz poziomy DPI i ich kolory, osobną oś pionową, liczbę poziomów, odpytywanie, wysokość podniesienia, debounce, prostowanie linii, światło, przyciski, uśpienie i ostrzeżenie o baterii. Panel przełącza też profile.

### Klawiatury

- Modele opisane na stronie ASUS podają cały efekt. Drugi kolor i tło zostają bez zmian.
- Modele znane tylko z G-Helpera podają sam numer efektu. Kolor, jasność i tempo mają w panelu oznaczenie, że klawiatura ich nie zgłasza.
- Klawisze zmienisz tylko w modelach mechanicznych ze strony ASUS.
- Punkt zadziałania, Rapid Trigger i martwe strefy mają Falchion Ace 75 HE, Falcata i TX75 Analog. Dla innych magnetycznych klawiatur nie znamy bezpiecznych zakresów.
- Odpytywanie ma tylko Azoth Extreme, a jasność ekranu rodzina Azoth z ekranem OLED.

### Odbiornik ROG Omni

Odbiornik `0B05:1ACE` obsługuje naraz mysz i klawiaturę, więc program pokazuje dwa panele. Nazwę modelu bierze z listy sparowanych urządzeń przy pierwszym odczycie.

- Gdy sparowane jest jedno urządzenie, drugi panel mówi, że nic z nim nie jest sparowane. Bez rozmowy z odbiornikiem nie da się tego wiedzieć wcześniej.
- Dwóch myszy na jednym odbiorniku nie da się rozróżnić po modelu, więc program żadnej nie zmienia.
- Odbiornik 8K `0B05:1AD0` używa tej samej listy. Strona ASUS obsługuje go tym samym kodem, ale żaden zapis rozmowy tego nie potwierdza.
- OpenRGB 1.1 nie zna odbiornika Omni. Światło ustawisz tylko w panelu urządzenia.

### Słuchawki

Delta II i Pelta to pierwsza generacja, a Delta II X, Pelta Core, Cetra i Gjallar druga. To samo polecenie ustawia w jednej opóźnienie, a w drugiej kasuje ustawienia. Dlatego generację wybiera dokładny numer USB, nigdy próba.

Żadne źródło nie podaje polecenia trwałego zapisu, więc panel obiecuje ustawienia tylko do odłączenia zasilania.

## Zapis

Program czyta ustawienia, wysyła różnice, czyta je ponownie i dopiero po zgodnym odczycie wysyła jedno polecenie zapisu. Jeśli w międzyczasie coś się zmieniło albo za odbiornikiem jest inny model, niczego nie wysyła.

Lista możliwych poleceń jest zamknięta w [command.rs](../integrations/asus/src/protocols/command.rs). Nie ma w niej kasowania ustawień, kalibracji, parowania, restartu ani aktualizacji oprogramowania, a testy sprawdzają to dla wszystkich wartości. Numerów, które ASUS oznacza jako niezdefiniowane, w tym bootloaderów, program nie otwiera i nie pokazuje.

## Gdzie źródła się różnią

| Sprawa | Co robimy |
| --- | --- |
| Przelicznik DPI w Gladius II, Strix Impact II, Strix Impact II Wireless, Chakram X i TUF M4 Air | nie pokazujemy DPI |
| Odpytywanie w ROG Pugio | nie pokazujemy, bo zapis mógłby trafić w prostowanie linii |
| Wysokość podniesienia „wysoka” ma numer 1 albo 2 | wysyłamy 1, a 2 pokazujemy jako „Inne” |
| Wysokość podniesienia po wybraniu podkładki | nie pokazujemy, bo zapis skasowałby dopasowanie |
| Wysokość podniesienia w myszach 60 000 i 65 000 DPI | nie pokazujemy, bo to samo polecenie zaczyna w innych kalibrację |
| Ostrzeżenie o baterii w klawiaturach z G-Helpera | nie pokazujemy, bo ASUS używa innego polecenia |
| Numer ostatniego profilu klawiatury | zero tylko w modelach z G-Helpera, a wynik sprawdza odczyt |
| Boczne przyciski Spatha X | nie pokazujemy |

## Czego nie ma

- 8000 Hz w myszach. ASUS wyłącza wtedy Motion Sync, a panel go nie pokazuje. Wartość ustawiona wcześniej zostaje na liście.
- Motion Sync, obrotu sensora, trybu stref, kalibracji podkładki, makr i kolorów pojedynczych klawiszy.
- Ustawień przełączników w Azoth II, Azoth 96 HE, Falchion Ace HFX i nowszych Falchion Ace HE.
- Korektora i tłumienia hałasu w drugiej generacji słuchawek. Nie wiadomo, które gotowe profile wolno nadpisać.
- Kierunku efektów klawiatur, obrazów na ekranach OLED i osobnych kolorów stref myszy. Światło myszy ustawia się jednakowo we wszystkich strefach.
- Ustawień przez Bluetooth. Urządzenie nie pokazuje wtedy potrzebnej kolekcji HID.

## Tylko rozpoznawane

| Model | Powód |
| --- | --- |
| ROG Spatha, Strix Evolve, GX860 Buzzard, ASUS MD200 | inny albo sprzecznie opisany protokół |
| Gladius II Wireless na kablu i Strix Impact II GUNDAM | dwa różne modele mają numer `189E` |
| Strix Scope, Scope TKL, Scope TKL PNK, Scope NX Wireless Deluxe, Claymore, TUF K5 i K7, Sagaris GK1100 | znane jest tylko światło, które obsługuje OpenRGB |
| Kithara, Clavis, Delta S, Cetra RGB, Cetra SpeedNova, Strix Go 2.4, etui Cetra II | nikt nie opisał ustawień |

TUF K1 ma tylko profile, bo jego pięć stref światła używa innego układu danych. ROG Strix Claw nie należy do katalogu peryferiów, bo ma numer innego producenta, `195D`.

## Podzespoły

Płyty główne, karty graficzne, chłodzenia, podkładki Balteus, stojaki Throne i monitory podświetla [prywatna sesja OpenRGB](rgb.md). Efekt zapiszesz w pamięci sprzętu, jeśli jego sterownik to obsługuje. Filtr włącza 297 z 305 detektorów ASUS.

| Pozostaje wyłączone | Powód |
| --- | --- |
| Płyty z podświetleniem tylko na magistrali SMBus | na tej samej magistrali są czujniki i pamięci RAM, a detektor działa także na płytach innych marek |
| Klawiatury laptopów, TUF Laptop, Strix SCAR, ROG Ally | wbudowanego urządzenia nie da się odłączyć, gdy przestanie odpowiadać |
| Obudowa dysku ROG Arion | światło ustawia się tą samą drogą, którą płyną dane |

Monitory i chłodzenia widać tylko w podświetleniu AsuNgine, bo hub nie ma dla nich osobnej kategorii.

## Źródła

- [Gear Link](https://gearlink.asus.com/en), publiczny konfigurator ASUS. Pochodzą z niego nazwy, numery, zakresy i polecenia najnowszych modeli. Kodu nie kopiowaliśmy.
- [G-Helper](https://github.com/seerge/g-helper), GPL-3.0. Fakty o starszych myszach i klawiaturach, bez kopiowania kodu.
- [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB), GPL-2.0. Lista podświetlanych numerów i układ danych światła, bez kopiowania kodu.
- [libratbag](https://github.com/libratbag/libratbag) i [ratbag-python](https://github.com/kyokenn/ratbag-python), MIT. Układ pól myszy.
- [squire-gear](https://github.com/phifogg/squire-gear), MIT, oraz [omni-control](https://github.com/wxtry/omni-control), MIT i Apache-2.0. Zapisy rozmów z odbiornikiem Omni, Azoth Extreme i Keris II Origin.

Testy uruchomisz poleceniem `cargo test --locked -p asus --lib`.
