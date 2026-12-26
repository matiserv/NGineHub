# Urządzenia Logitech G: co mają i co z tego obejmie LifeNgine

Stan na 25 grudnia 2026. Źródła: pliki G HUB 2026.8 na tym komputerze oraz kod
OpenLogi, Solaar, libratbag, jądra Linuksa i OpenRGB. Na sprzęcie sprawdzona jest
tylko kierownica G29. Reszta to wiedza z tych źródeł.

## Co jaka rodzina oferuje

| Rodzina | Funkcje | Obsługa |
|---|---|---|
| Myszy (G203–G903, G502, PRO, PRO X SUPERLIGHT i inne) | DPI, częstotliwość raportów, światła, bateria, przyciski, profile w pamięci | wspólna warstwa HID++, razem z akcjami przycisków i edycją profili w formatach 1–5 |
| Klawiatury (G213–G915, PRO, PRO X TKL) | światła całe i na klawisz, klawisze G, M i MR, jasność, częstotliwość, tryb gry | wspólna warstwa HID++, razem ze światłami na klawisz i zestawami M1–M3; bez MR, trybu gry i profili w pamięci |
| Słuchawki G533, G535, G633/635, G733, G933/935, PRO X | podsłuch mikrofonu, korektor, bateria, światła | wspólna warstwa HID++ |
| Słuchawki PRO X 2, PRO X 3, G522, G325 | bateria, podsłuch, uśpienie, korektor | osobny protokół „Centurion”: bateria, podsłuch i uśpienie, a w G325 także redukcja szumów i ogranicznik głośności; bez korektora |
| Głośniki G560 | światła | wspólna warstwa HID++ |
| Kierownice G25, G27, DFGT, G29, G923 PS | zakres 40–900°, diody (G27, G29) | te same komendy co G29 |
| Kierownice G920, G923 Xbox | zakres, siła przez funkcję 8123 | nazwa i dane z HID++, siła zostaje w sterowniku Logitech |
| Kierownice PRO, RS50 | zakres do 2700°, moc, tłumienie, filtr | zakres przez funkcję 8138 |
| G602 | DPI i częstotliwość | wspólna warstwa HID++; numery czujników i listę czułości podaje inaczej niż reszta myszy |
| G300, G600 | trzy profile w pamięci: DPI, częstotliwość, kolor, przyciski | własne raporty HID, bez HID++ |
| G5, G9, G9x, G100s, G400, G500, G700, G13, G15, G19, G105, G110, G510, G710+, G35, G330, G430, G930, ASTRO A20 X, A50 | różne | tylko nazwa: protokołu nie znamy albo nie obsługujemy |
| G435, joysticki, kamery | własne protokoły | nieobjęte |

## Czego program celowo nie robi

- Nie zapisuje pamięci urządzenia sam z siebie, tylko po naciśnięciu przycisku
  zapisu. Przy profilu myszy robi kopię na dysku, zapisuje tylko zmienione
  sektory, odczytuje je z powrotem i cofa zapis, gdy coś się nie zgadza.
- Nie zapisuje makr w pamięci myszy. Te, które już tam są, zostawia bez zmian.
- Nie pozwala zabrać myszy lewego przycisku.
- Nie aktualizuje oprogramowania urządzeń. Nieudana aktualizacja może je trwale
  uszkodzić.
- Nie używa funkcji oznaczonych jako wewnętrzne lub ukryte.
- Nie paruje i nie przełącza urządzeń bezprzewodowych.
- Nie obiecuje trwałości, której nie da się potwierdzić. Co zostaje
  w urządzeniu, opisuje rozdział „Co zostaje w urządzeniu”.

## Co zostaje w urządzeniu

| Urządzenie | Zostaje | Działa tylko z programem |
|---|---|---|
| Mysz z pamięcią 8100 w formacie 1–5 | DPI, częstotliwość do 1000 Hz, przyciski, światło, prostowanie ruchu, jeśli profil je ma | wspólne efekty, makra i skróty LifeNgine |
| Mysz z formatem 6 lub 7 | nic, bo źródła podają sprzeczny układ DPI | DPI, częstotliwość |
| Światła 8070 od wersji 2 i 8071, gdy strefy zgłaszają zapis | jeden efekt producenta z kolorem, tempem i jasnością | wspólne efekty i kolory klawiszy |
| Jasność 8040 | gdy urządzenie zgłasza bit zapisu | w pozostałych |
| G300, G600 | cały profil | – |
| Podsłuch, korektor i czas uśpienia słuchawek | nie wiadomo, więc panel mówi „do odłączenia” | program ustawia je ponownie po podłączeniu (HID++) |

Efekt zapisany przez 8070 lub 8071 nie ma sensu w myszy z pamięcią 8100. Przy
starcie i przy zmianie profilu mysz ładuje światło z profilu i zasłania tamten
efekt. Dlatego w takiej myszy zapisujemy światło wyłącznie w profilu.

Bajt zapisu w obu funkcjach znaczy co innego, więc nie mają wspólnej stałej:

| Funkcja | Bajt 12 | Znaczenie |
|---|---|---|
| 8070 fn3 | 0 | tylko RAM |
| 8070 fn3 | 1 | RAM i EEPROM |
| 8071 fn1 | 1 | tylko RAM |
| 8071 fn1 | 3 | RAM i EEPROM |

W 8310 pierwszy bajt 02 polecenia zapisu korektora prawdopodobnie oznacza
pamięć, ale żadne źródło tego nie potwierdza. Wysyłamy 00.

## Zapis HID++ 2.0

Pakiet: `[raport, urządzenie, miejsce funkcji, numer<<4 | znak, parametry…]`.
Raport `10` ma 7 bajtów, `11` 20 bajtów, `12` 64 bajty. Liczby są zapisane od
starszego bajtu, chyba że napisano inaczej. Urządzenie `FF` to kabel albo sam
odbiornik, a 1 i dalej to urządzenia za odbiornikiem.

| Funkcja | Wywołania |
|---|---|
| 0000 | fn0 `[id]` → `[miejsce, znaczniki, wersja]`; fn1 `[0,0,x]` → `[wersja, podwersja, x]` |
| 0001 | fn0 → `[liczba]`; fn1 `[i]` → `[id, znaczniki, wersja]`; znaczniki 20 wewnętrzna, 40 ukryta |
| 0003 | fn0 → `[moduły, numer×4, –, –, model 3×u16]`; fn1 `[i]` → `[typ, 3 litery, numer, wydanie, kompilacja u16]` |
| 0005 | fn0 → `[długość]`; fn1 `[od]` → znaki; fn2 → `[typ]`: 0 klawiatura, 3 mysz, 8 słuchawki, 10 kierownica, 14 głośniki |
| 1000 | fn0 → `[%, następny %, stan]` |
| 1001 | fn0 → `[mV u16, znaczniki]`, bit 7 zasilanie z zewnątrz |
| 1004 | fn0 → `[poziomy, bit 1: zna %]`; fn1 → `[%, poziom, stan]` |
| 1F20 | fn0 → `[mV u16, znaczniki]`: 01 rozładowuje, 03 ładuje, 07 pełna; od wersji 2 fn1 → `[minuty do uśpienia]`, fn2 `[minuty]`, 0 to nigdy |
| 2201 | fn0 → `[czujniki]`; fn1 `[s]` → `[s, lista u16 do zera]`, wartość od E000 to krok; fn2 `[s]` → `[s, dpi, domyślne]`; fn3 `[s, dpi]` |
| 2202 | fn1 `[s]` → `[s, poziomy, bit 0: oś Y, bit 1: wysokość]`; fn2 `[s, oś, strona]`; fn5 `[s]` → `[s, X, domX, Y, domY, wysokość]`; fn6 `[s, X, Y, wysokość]` |
| 8060 | fn0 → `[maska]`, bit n to n+1 ms; fn1 → `[ms]`; fn2 `[ms]` |
| 8061 | fn1 → `[–, maska]`; fn2 `[połączenie]` → `[n]`; fn3 `[n]`; n 0–6: 125–8000 Hz |
| 8040 | fn0 → `[max u16, …]`, min u16 na 4; fn1 → `[u16]`; fn2 `[u16]` |
| 8070 | fn0 → `[strefy]`; fn1 `[z]` → `[z, miejsce u16, efekty]`; fn2 `[z, e]` → `[z, e, efekt u16, …]`; fn3 `[z, e, P0…P9, **0**]`; fn8 `[1, 1]` przejmuje światła; fn14 `[z, 1]` → zapisany efekt |
| 8071 | fn0 `[FF,FF,0]` → `[–, –, strefy]`; fn0 `[z,FF,0]` → `[–, –, miejsce u16, efekty]`; fn0 `[z,e,0]` → `[–, –, efekt u16]`; fn1 `[z, e, P0…P9, **1**]`; fn5 `[1, 1, 0]` przejmuje światła |
| 8010 | fn0 → `[liczba]`; fn2 `[1]` przejmuje, `[0]` oddaje; zdarzenie 0: maska u32 **od młodszego bajtu** |
| 8020 | fn0 → `[liczba]`; fn1 `[maska świateł]`; zdarzenie 0: maska M1–M3 |
| 8080 | fn0 → `[rodzaje u16]`; fn1 `[rodzaj u16]` → `[liczba u16]`; fn3 w raporcie `12`: `[rodzaj u16, liczba u16, (klawisz, R, G, B)×n]`, n do 14; fn5 pokazuje |
| 8081 | fn0 `[0, strona]` → mapa stref od bajtu 2; fn1 `[strefa, R, G, B]×4`; fn6 `[R, G, B, strefa×13]`; fn7 `[**0**, 0, 0, 0, 0]` pokazuje. Strefa to kod HID minus 3, a dla Ctrl, Shift, Alt i Win minus 78 (szesnastkowo) |
| 8110 | fn0 → `[liczba]`; fn1 start, fn2 stop; fn3 → `[przycisk na miejsce…]`; fn4 zmienia, 0 wycisza; zdarzenie 0: maska u16 |
| 1B04 | fn0 → `[liczba]`; fn1 `[i]` → `[numer u16, zadanie u16, znaczniki]`, bit 5: da się przejąć; fn3 `[numer u16, 3 przejmij / 2 oddaj, 0, 0]`; zdarzenie 0: do czterech numerów u16 |
| 8100 | fn0 → opis pamięci; fn1 `[1 pamięć, 2 komputer]`; fn2 → `[tryb]`; fn3 `[sektor u16]` wybiera profil; fn4 → `[sektor u16]`; fn5 `[sektor u16, miejsce u16]` → 16 bajtów; fn6 `[sektor u16, 0, 0, rozmiar u16]`, fn7 `[16 bajtów]`, fn8 koniec zapisu |
| 8300 | fn0 → `[0–100]`; fn1 `[poziom]` |
| 8310 | fn0 → `[pasma, ±dB, –, min i8, max i8]`; fn1 `[i]` → `[i, Hz u16×7]`; fn2 `[1]` → wzmocnienia i8; fn3 `[**0**, i8…]` |

Efekty: 01 stały (RGB), 03 cykl (okres P5–P6, jasność P7), 0A oddech (RGB, okres
P3–P4, jasność P6). Pogrubiony bajt oznacza zmianę bez zapisu w pamięci.

### Wspólne RGB

Hub może uruchomić `lifengine-engine.exe --rgb-only` bez włączania zarządzania
urządzeniami. Ten tryb odczytuje identyfikację, efekty strefowe HID++ i listę
świateł klawiszy.
Nie uruchamia obsługi kierownicy, kalibracji, makr ani profili gier. Nie zmienia
trybu pamięci ani przypisań przycisków. Gdy synchronizacja jest wyłączona i żadne
z podłączonych urządzeń nie ma wyglądu z programu, oddaje światła i kończy pracę. Otwarcie panelu LifeNgine przełącza ten sam
proces na pełną obsługę po zwolnieniu dotychczasowych uchwytów USB.

Synchronizacja działa na myszach, klawiaturach, słuchawkach i głośnikach,
również przez obsługiwane odbiorniki. Urządzenie musi zgłosić stały kolor we
wszystkich strefach i zaakceptować sterowanie światłami z komputera. Sprzęt
wymagający przełączenia profilu w pamięci może odmówić takiego polecenia.
Każda strefa i każdy klawisz dostają kolor ze swojego miejsca na biurku. Silnik
wysyła tylko to, co zmieniło się od poprzedniej klatki, i uwzględnia tylko egzemplarze widoczne na mapie 2D. Każda mysz ma osobny
identyfikator, także za odbiornikiem. Po ukryciu urządzenia na mapie lub
wyłączeniu synchronizacji wraca własny wygląd urządzenia, a bez niego światła
oddajemy urządzeniu. Testy z symulacją HID++
sprawdzają, że zmiana trafia wyłącznie do RAM. Dla
[8070](https://github.com/mevdschee/logirgb/blob/main/research/8070-color-led-effects.md)
w wersjach 1–5 bajt 12 funkcji 3 ma wartość 0. Dla
[8071](https://github.com/mevdschee/logirgb/blob/main/research/8071-rgb-effects.md)
w wersjach 1–4 bajt 12 funkcji 1 ma wartość 1. Działanie na konkretnej rewizji
sprzętu wymaga potwierdzenia.

### Własny wygląd urządzenia

Efekty, palety i kolory klawiszy pochodzą ze wspólnego katalogu NGineHub, a ich
zapis leży w `%LOCALAPPDATA%\NGineHub\lights.json`. Silnik liczy klatki i wysyła
je wyłącznie do RAM, tymi samymi poleceniami co wspólne RGB. Każdą wysłaną klatkę
publikuje też dla podglądu w panelu. Miejsca stref podaje samo urządzenie: 1
główna, 2 logo, 3 lewa, 4 prawa. Klawisz G, logo albo znaczek bierze kolor
z najbliższego zwykłego klawisza. Po trzech odmowach z rzędu silnik przestaje
wysyłać klatki do następnej zmiany ustawień.

Światła zapisane przez starsze wydania w `lifengine.json` silnik przenosi raz,
przy pierwszym podłączeniu urządzenia. Efekt producenta w pamięci urządzenia
dalej ustawia się w kartach wspólnego panelu.

### Rozpoznawanie urządzeń w hubie

Skan pyta Windows o obecne identyfikatory USB. Korzysta z tabeli kierownic
i z `core/src/catalog.rs`. Numery pochodzą z
[libratbag](https://github.com/libratbag/libratbag/tree/master/data/devices),
[OpenRGB](https://github.com/CalcProgrammer1/OpenRGB/blob/master/Controllers/LogitechController/LogitechControllerDetect.cpp),
[g810-led](https://github.com/MatMoul/g810-led/blob/master/src/classes/Keyboard.h),
[HeadsetControl](https://github.com/Sapd/HeadsetControl/tree/master/lib/devices),
[usb.ids](https://github.com/usbids/usbids/blob/master/usb.ids)
i [G560 oraz G635](https://manuals.plus/devices/usb/046d/device/0a78). Numery
C09A, C09B, C0A0, C0A4, C0A7 i C0A8 znamy tylko ze zgłoszeń do libratbag
i zrzutów, a nie z wydanego kodu. Numeru C232 nie ma w tabeli, bo źródła
przypisują go różnym urządzeniom. Numery odbiorników są z
[Solaar](https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/base_usb.py).
Urządzenie z katalogu nazywa się zawsze tak jak w katalogu, więc nazwa nie
zmienia się po starcie silnika. Jedno urządzenie USB to jedna pozycja. Kanał HID,
którego nie da się z nim powiązać (na przykład wirtualna mysz G HUB), pomijamy.
Działający silnik przekazuje także nazwy urządzeń znane z ostatniego skanu
HID++. Samo podłączenie odbiornika nie potwierdza obecności przypisanej myszy
ani klawiatury. Odczyt listy nie uruchamia silnika ani nie wysyła poleceń USB.

## Profil w pamięci myszy

Sektor 0 to spis: `[sektor u16, włączony, 0]` na profil, koniec `FFFF 0000`. Sektory
fabryczne zaczynają się od 0101 i nikt ich nie zapisuje. Ostatnie dwa bajty każdego
sektora to suma CRC-16 (wielomian 1021, początek FFFF).

| Bajty | Zawartość |
|---|---|
| 0 | milisekundy między raportami |
| 1–2 | numer poziomu DPI na start i na czas trzymania |
| 3–12 | pięć poziomów DPI, u16 **od młodszego bajtu**, 0 to wyłączony |
| 32–95, 96–159 | po 16 przycisków: zwykłe i z G-Shift, po 4 bajty |
| 160–207 | nazwa, UTF-16 od młodszego bajtu |
| 208–251 | cztery opisy świateł po 11 bajtów |

Przycisk: `80 01 maska u16` mysz, `80 02 dodatki klawisz` klawiatura, `80 03 u16`
multimedia, `90 kod` działanie samej myszy, `80 00` nic, `00 …` makro.

## G300 i G600

Układ z libratbag (MIT):
[G300](https://github.com/libratbag/libratbag/blob/master/src/driver-logitech-g300.c),
[G600](https://github.com/libratbag/libratbag/blob/master/src/driver-logitech-g600.c).
Raporty F3, F4 i F5 to trzy profile, a F0 wybiera profil (`80 | nr<<4`) i poziom
czułości (`40 | nr<<1`). Zapisujemy cały raport, ale zmieniamy tylko bajty
opisane niżej. Resztę odsyłamy taką, jaką podała mysz.

| Pole | G300, 35 bajtów | G600, 154 bajty |
|---|---|---|
| Kolor | 1, bity 0–2 | 1–3 RGB |
| Efekt i czas cyklu w sekundach | brak | 4: 0 stały, 1 oddech, 2 cykl; 5: 1–15 |
| Częstotliwość | 2: 0–3 to 1000, 125, 250, 500 Hz | 11: 1000 / (n + 1) Hz |
| Zwykły poziom | najstarszy bit poziomu | 13, od 1 |
| Cztery poziomy DPI | 3–6, krok 250, do 2500 | 14–17, krok 50, 200–8200, 0 wyłącza |
| Przyciski po 3 bajty | 8, dziewięć sztuk | 31, dwadzieścia sztuk |

Drugiej warstwy przycisków G600 i jej koloru program nie zmienia.

## Centurion

Fakty z [HeadsetControl](https://github.com/Sapd/HeadsetControl/tree/master/lib/devices),
bez kopiowania kodu (GPL-3). Ramka ma 64 bajty na interfejsie 3, strona FFA0:
`[51]` w PRO X 2 albo `[50 23]` w pozostałych, potem długość + 1, 0 i treść.
Funkcja 0003 odbiornika to most. Pytanie do słuchawek ma postać
`[most, 11, 0, długość, 0, funkcja, nr<<4 | 1, parametry…]`, a odpowiedź
przychodzi jako zdarzenie mostu.

| Funkcja | Wywołania |
|---|---|
| 0104 | fn0 → `[%, –, ładowanie]` |
| 0108 | fn0 → `[minuty, przygaszenie, zgaszenie]`; fn1 to samo w G522 i PRO X 3, a w PRO X 2 i G325 same minuty |
| 0604 | fn0 → `[mikrofon, –, –, poziom]`; fn1 `[mikrofon, FF, poziom]`, 0–9, a w PRO X 2 0–100 |
| 0602, 060D | tylko G325: redukcja szumów i ogranicznik; fn0 odczyt, fn1 `[0 lub 1]` |

Korektora (020D, 0636), komunikatów głosowych (060B) i diody wyciszenia (0601)
nie da się odczytać z powrotem albo nie znamy ich pełnego opisu, więc ich nie ma.
ASTRO A20 X ma inny interfejs i nie był sprawdzony, dlatego zostaje sama nazwa.
