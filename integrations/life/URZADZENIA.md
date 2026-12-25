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
| Słuchawki PRO X 2, G522 | bateria, podsłuch, korektor | nieobjęte: inny protokół („Centurion”) |
| Głośniki G560 | światła | wspólna warstwa HID++ |
| Kierownice G25, G27, DFGT, G29, G923 PS | zakres 40–900°, diody (G27, G29) | te same komendy co G29 |
| Kierownice G920, G923 Xbox | zakres, siła przez funkcję 8123 | nazwa i dane z HID++, siła zostaje w sterowniku Logitech |
| Kierownice PRO, RS50 | zakres do 2700°, moc, tłumienie, filtr | zakres przez funkcję 8138 |
| G600, G602, G13, G930, G435, joysticki, kamery | własne protokoły | nieobjęte |

## Czego program celowo nie robi

- Nie zapisuje pamięci urządzenia sam z siebie. Profil myszy zapisuje dopiero po
  naciśnięciu „Zapisz w myszy”: robi kopię na dysku, zapisuje tylko zmienione
  sektory, odczytuje je z powrotem i cofa zapis, gdy coś się nie zgadza.
- Nie zapisuje makr w pamięci myszy. Te, które już tam są, zostawia bez zmian.
- Nie pozwala zabrać myszy lewego przycisku.
- Nie aktualizuje oprogramowania urządzeń. Nieudana aktualizacja może je trwale
  uszkodzić.
- Nie używa funkcji oznaczonych jako wewnętrzne lub ukryte.
- Nie paruje i nie przełącza urządzeń bezprzewodowych.
- Pozostałe ustawienia, czyli światła, DPI i przyciski, działają tylko, dopóki
  działa program.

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
| 1F20 | fn0 → `[mV u16, znaczniki]`: 01 rozładowuje, 03 ładuje, 07 pełna |
| 2201 | fn0 → `[czujniki]`; fn1 `[s]` → `[s, lista u16 do zera]`, wartość od E000 to krok; fn2 `[s]` → `[s, dpi, domyślne]`; fn3 `[s, dpi]` |
| 2202 | fn1 `[s]` → `[s, poziomy, bit 0: oś Y, bit 1: wysokość]`; fn2 `[s, oś, strona]`; fn5 `[s]` → `[s, X, domX, Y, domY, wysokość]`; fn6 `[s, X, Y, wysokość]` |
| 8060 | fn0 → `[maska]`, bit n to n+1 ms; fn1 → `[ms]`; fn2 `[ms]` |
| 8061 | fn1 → `[–, maska]`; fn2 `[połączenie]` → `[n]`; fn3 `[n]`; n 0–6: 125–8000 Hz |
| 8040 | fn0 → `[max u16, …]`, min u16 na 4; fn1 → `[u16]`; fn2 `[u16]` |
| 8070 | fn0 → `[strefy]`; fn1 `[z]` → `[z, miejsce u16, efekty]`; fn2 `[z, e]` → `[z, e, efekt u16, …]`; fn3 `[z, e, P0…P9, **0**]`; fn8 `[1, 1]` przejmuje światła |
| 8071 | fn0 `[FF,FF,0]` → `[–, –, strefy]`; fn0 `[z,FF,0]` → `[–, –, miejsce u16, efekty]`; fn0 `[z,e,0]` → `[–, –, efekt u16]`; fn1 `[z, e, P0…P9, **1**]`; fn5 `[1, 1, 0]` przejmuje światła |
| 8010 | fn0 → `[liczba]`; fn2 `[1]` przejmuje, `[0]` oddaje; zdarzenie 0: maska u32 **od młodszego bajtu** |
| 8020 | fn0 → `[liczba]`; fn1 `[maska świateł]`; zdarzenie 0: maska M1–M3 |
| 8080 | fn0 → `[rodzaje u16]`; fn1 `[rodzaj u16]` → `[liczba u16]`; fn3 w raporcie `12`: `[rodzaj u16, liczba u16, (klawisz, R, G, B)×n]`, n do 14; fn5 pokazuje |
| 8081 | fn0 `[0, strona]` → mapa stref od bajtu 2; fn6 `[R, G, B, strefa×13]`; fn7 `[**0**, 0, 0, 0, 0]` pokazuje. Strefa to kod HID minus 3, a dla Ctrl, Shift, Alt i Win minus 78 (szesnastkowo) |
| 8110 | fn0 → `[liczba]`; fn1 start, fn2 stop; fn3 → `[przycisk na miejsce…]`; fn4 zmienia, 0 wycisza; zdarzenie 0: maska u16 |
| 1B04 | fn0 → `[liczba]`; fn1 `[i]` → `[numer u16, zadanie u16, znaczniki]`, bit 5: da się przejąć; fn3 `[numer u16, 3 przejmij / 2 oddaj, 0, 0]`; zdarzenie 0: do czterech numerów u16 |
| 8100 | fn0 → opis pamięci; fn1 `[1 pamięć, 2 komputer]`; fn2 → `[tryb]`; fn3 `[0, profil od 1]`; fn5 `[sektor u16, miejsce u16]` → 16 bajtów; fn6 `[sektor u16, 0, 0, rozmiar u16]`, fn7 `[16 bajtów]`, fn8 koniec zapisu |
| 8300 | fn0 → `[0–100]`; fn1 `[poziom]` |
| 8310 | fn0 → `[pasma, ±dB, –, min i8, max i8]`; fn1 `[i]` → `[i, Hz u16×7]`; fn2 `[1]` → wzmocnienia i8; fn3 `[**0**, i8…]` |

Efekty: 01 stały (RGB), 03 cykl (okres P5–P6, jasność P7), 0A oddech (RGB, okres
P3–P4, jasność P6). Pogrubiony bajt oznacza zmianę bez zapisu w pamięci.

### Wspólne RGB

Hub może uruchomić `lifengine-engine.exe --rgb-only` bez włączania zarządzania
urządzeniami. Ten tryb odczytuje identyfikację i efekty strefowe HID++.
Nie uruchamia obsługi kierownicy, kalibracji, makr ani profili gier. Nie zmienia
trybu pamięci ani przypisań przycisków. Po wyłączeniu synchronizacji oddaje
światła urządzeniom i kończy pracę. Otwarcie panelu LifeNgine przełącza ten sam
proces na pełną obsługę po zwolnieniu dotychczasowych uchwytów USB.

Synchronizacja działa na myszach, klawiaturach, słuchawkach i głośnikach,
również przez obsługiwane odbiorniki. Urządzenie musi zgłosić stały kolor we
wszystkich strefach i zaakceptować sterowanie światłami z komputera. Sprzęt
wymagający przełączenia profilu w pamięci może odmówić takiego polecenia.
Strefy dostają kolor ze środka urządzenia na biurku. Silnik pomija powtórki
i uwzględnia tylko egzemplarze widoczne na mapie 2D. Każda mysz ma osobny
identyfikator, także za odbiornikiem. Po ukryciu urządzenia na mapie lub
wyłączeniu synchronizacji silnik przywraca lokalny efekt albo oddaje sterowanie
urządzeniu. Testy z symulacją HID++
sprawdzają, że zmiana trafia wyłącznie do RAM. Dla
[8070](https://github.com/mevdschee/logirgb/blob/main/research/8070-color-led-effects.md)
w wersjach 1–5 bajt 12 funkcji 3 ma wartość 0. Dla
[8071](https://github.com/mevdschee/logirgb/blob/main/research/8071-rgb-effects.md)
w wersjach 1–4 bajt 12 funkcji 1 ma wartość 1. Działanie na konkretnej rewizji
sprzętu wymaga potwierdzenia.

### Lokalne tło świateł

W trybach „Oddech” i „Zmiana kolorów” LifeNgine zapisuje kolor tła w profilu
aplikacji dla konkretnego urządzenia. Czerń korzysta ze sprzętowego efektu.
Przy innym tle silnik wylicza kolejne kolory i wysyła je wyłącznie do RAM,
o ile urządzenie obsługuje opisane wyżej polecenia. Podgląd pokazuje jeden
cykl od lewej do prawej. Na klawiaturze w trybie „Każdy klawisz osobno”
zmiana tła dotyczy tylko klawiszy bez własnego koloru.

### Rozpoznawanie urządzeń w hubie

Skan pyta Windows o obecne identyfikatory USB. Korzysta z tabeli kierownic,
wybranych pozycji z [USB ID Repository](https://usb-ids.gowdy.us/read/UD/046d)
i identyfikatorów [G560 oraz G635](https://manuals.plus/devices/usb/046d/device/0a78).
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
