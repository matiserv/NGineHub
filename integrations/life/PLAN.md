# Plan: LifeNgine, zamiennik G HUB w Rust + GPUI

Plan z 25.12.2026, zaakceptowany, z naniesionym stanem prac. Program należy do rodziny SteelNgine i
HyperNgine.

## 1. Decyzje

| Temat | Wybór |
| --- | --- |
| Sprzęt | na początku sama G29, potem wszystkie urządzenia Logitech G (opis w `URZADZENIA.md`) |
| G HUB | zostaje sam sterownik siły zwrotnej (FFB), reszta G HUB nie działa w tle |
| Dodatki | podgląd na żywo i testy FFB, diody z telemetrii, automatyczne profile gier, makra |
| Gry | Assetto Corsa, Assetto Corsa EVO, Euro Truck Simulator 2, inne przez zwykły profil |
| Wygląd | kolory, kroje i kontrolki SteelNgine |

## 2. Co ustalił research

### Sprzęt

- Baza G HUB zna jedno urządzenie Logitech: G29. Ostatnio podłączone 18.10.2026.
- Historia USB Windows pokazuje dwa identyfikatory, `046D:C260` i `046D:C24F`, w tej samej
  rewizji 8900. To jedna kierownica w dwóch trybach: PS4 i natywnym. FFB na PC działa w natywnym.

### Obecne ustawienia do zachowania

| Element | Wartość |
| --- | --- |
| Zakres obrotu | 900° |
| Czułość kierownicy i pedałów | 50, krzywa liniowa (czyli bez zmiany sygnału) |
| Sprężyna centrująca | 20 |
| Tłumienie | 10 |
| Przyciski i G-Shift | domyślne, bez własnych przypisań i makr |
| Profile gier | jeden, automatyczne przełączanie wyłączone |
| Assetto Corsa | obrót 900°, siła 100%, minimalna siła 5%, gamma hamulca 2,4 (to zostaje w grze) |

### Skąd bierze się siła w grach

Gra woła DirectInput, a ten wczytuje do niej `jerry_forcefeedback_x64.dll` (lub `x86`) z
`C:\Program Files\Logitech\Direct Input Force Feedback`. Biblioteka jest podpisana przez Logitech
i zapisuje polecenia prosto do kierownicy. Nie widać w niej żadnej łączności z agentem G HUB.
SDK kierownicy, którym gry sterują diodami i zakresem, również przechodzi przez DirectInput.

Próba z 25.12.2026 potwierdziła to dla siły. Siła, przy której kierownica zaczyna się ruszać:

| Próba | G HUB włączony | G HUB zamknięty | Kabel przepięty, G HUB zamknięty |
| --- | --- | --- | --- |
| w lewo | 21, 20, 20% | 21, 19, 19% | 20, 20, 19% |
| w prawo | 21, 20, 23% | 20, 20, 20% | 21, 20, 21% |
| średnio | 20,8% | 19,8% | 20,2% |

Różnice mieszczą się w rozrzucie prób. Sprężyna, tłumienie i wibracja uruchamiają się bez błędów,
ale nikt jeszcze nie ocenił ich ręką. W grze też jeszcze nie sprawdzano.

### Tryb po podłączeniu

Po włożeniu kabla kierownica zgłasza się jako PS4 (`C260`) i bez G HUB już tak zostaje, bez siły.
Przełącza ją pakiet `30 F8 09 05 01`, wysłany przez WinUSB na wyjście przerwaniowe. Musi mieć
dokładnie pięć bajtów: dopełniony zerami nie zadziałał. Kierownica wraca w trybie natywnym po 1,4 s.

W trybie PS4 Windows podpina ją pod sterownik `logi_win_usb` z G HUB. To drugi, obok biblioteki
siły, powód, żeby G HUB został na dysku.

Dodatni kierunek siły w DirectInput pcha w lewo. Nieruszana kierownica nie wysyła raportów, ale
odpowiada na bezpośrednie pytanie o położenie (`HidD_GetInputReport`).

### Filtr Logitech

Sterownik `logi_generic_hid_filter` ma jeden znacznik dla każdego przycisku i każdej osi. Oznaczony
przycisk znika z gier, a oznaczona oś zamiera. Ukrywanie i przywracanie przycisku sprawdzone na G29.

### Krzywe osi

Liczy je inny sterownik Logitech, `logi_joy_xlcore`, i robi to także bez G HUB. Czułość 50 to linia
prosta. Krzywa rozciąga się między końcami osi, które sterownik już widział, więc po podłączeniu
każda oś musi raz dojść do obu końców. Dla kierownicy wystarczy skręcić o około 25° w każdą stronę:
silnik ustawia wtedy na ułamek sekundy najmniejszy zakres i sterownik widzi koniec. Kierownica się
przy tym nie rusza, sprawdzone na G29.

### Tłumienie

G HUB zapisuje dla G29 tłumienie (u Ciebie 10), ale do tej kierownicy nigdy go nie wysyła. LifeNgine
robi je sam, siłą w ostatnim z czterech miejsc kierownicy, i tylko poza grami z listy.

## 3. Budowa

```
Gra ──► DirectInput ──► biblioteka FFB Logitecha ──► G29      (bez zmian)
                                                      ▲
lifengine-engine ── zakres, diody, sprężyna ─────────┘
      │  ▲
      │  └── stan kierownicy, telemetria gier
      ▼
klawisze i makra                lifengine (okno GPUI) ◄──► silnik
```

- **Silnik** działa w tle z ikoną w zasobniku: kierownica, profile, diody, makra.
- **Okno** można zamknąć, silnik pracuje dalej.
- **Wtyczka ETS2** to mała biblioteka, którą gra wczytuje przez oficjalne SDK telemetrii.

Z SteelNgine biorę kontrolki, ikony, pola tekstowe, komunikację okna z silnikiem, autostart,
zasobnik i odtwarzanie makr. Projekt jest osobny, a tamten zostaje nietknięty.

Zasada bezpieczeństwa: gdy działa gra, silnik zmienia tylko zakres i diody. Nie dotyka sił,
żeby nie nadpisywać tego, co wysyła gra. Do procesów gier niczego nie wstrzykuje.

## 4. Okno

| Grupa | Zakładka | Zawartość |
| --- | --- | --- |
| Urządzenia | Kierownica | kierownica i pedały na żywo, zakres 40–900°, sprężyna, tłumienie, czułość osi |
| | Siła | próby: w lewo, w prawo, sprężyna, tłumienie, wibracja |
| | Diody | obroty z gry, stałe albo zgaszone, próba diod |
| | Inne urządzenia | myszy, klawiatury, słuchawki, głośniki: tylko to, co same zgłaszają |
| Granie | Przyciski | akcje przycisków, druga warstwa z G-Shift, ukrywanie przed grą |
| | Makra | nagrywanie i sposób powtarzania |
| | Gry | profil dla każdej gry, dodatek do symulatorów ciężarówek |
| | Program | autostart LifeNgine i G HUB |

## 5. Etapy

**0. Próba na kierownicy.** Narzędzie w konsoli `lifengine-probe`, bez okna:

- [x] zakres i diody: kierownica przyjmuje polecenia, także bez G HUB (diody do potwierdzenia wzrokiem)
- [x] FFB przez DirectInput przy zamkniętym G HUB
- [ ] odczyt pedałów i przycisków (położenie kierownicy sprawdzone, reszta czeka na naciśnięcie)
- [x] ponowne podłączenie bez G HUB i przełączenie z trybu PS4 na natywny
- [x] jak G HUB ustawia krzywe osi: przez sterownik `logi_joy_xlcore`

**1. Podstawa, gotowe.** Silnik, okno, zakładki Kierownica i Program. Zamiast importu z G HUB program
startuje z tymi samymi wartościami: 900° i sprężyna 20%.

**2. Siła i Diody, gotowe.** Próba narasta łagodnie i gaśnie po obrocie o 45°. Rozpędem
kierownica zatrzymała się po 55° i 73°.

**3. Przyciski i makra, gotowe.** Klawisze, skróty, mysz, multimedia, programy, makra i G-Shift.

**4. Gry, gotowe.** Sprawdzone na kierownicy z udawaną grą.

**5. Telemetria, gotowe, ale niesprawdzone w prawdziwych grach.**

| Gra | Źródło obrotów | Uwagi |
| --- | --- | --- |
| Assetto Corsa | pamięć współdzielona `acpmf_*` | podaje też model auta |
| Assetto Corsa EVO | pamięć współdzielona `acevo_pmf_*` | od wersji 0.6, układ opisany przez społeczność |
| ETS2 | własna wtyczka do SDK telemetrii | gra przy starcie pokazuje komunikat o SDK |

Zakres dla auta w Assetto Corsa wymaga zmiany w dwóch miejscach naraz: w kierownicy i w `LOCK` w
`controls.ini`. Gra nie podaje zakresu auta, więc wartość wpisujesz raz, a program ją pamięta.
Domyślnie wyłączone, z kopią pliku. EVO dostaje jeden zakres dla całej gry. Tego jeszcze nie ma.

**6. Przejęcie po G HUB.** Instalator i przełącznik autostartu G HUB są gotowe. Przełącznik robi to
samo, co Menedżer zadań, więc nie wymaga administratora. Usługa aktualizacji G HUB zostaje.

**7. Inne urządzenia.** Wspólna warstwa HID++ gotowa, sprawdzona tylko na udawanych urządzeniach.

**8. Reszta funkcji G HUB, gotowe.** Czułość osi, połączone pedały i tłumienie w kierownicy. Akcje
przycisków myszy, zestawy M1–M3, światła pojedynczych klawiszy i edycja profili w pamięci myszy.

## 6. Kiedy uznamy, że nic nie stracono

- [ ] Siła w Assetto Corsa odczuwalnie taka sama z G HUB i bez niego.
- [ ] Gra dalej steruje diodami, jeśli robiła to wcześniej.
- [ ] Zakres, sprężyna i tłumienie zgadzają się z tym, co ustawiał G HUB.
- [ ] Kierownica działa po starcie Windows, uśpieniu i ponownym podłączeniu.
- [ ] Silnik sam przełącza kierownicę z trybu PS4 po starcie Windows i po podłączeniu.
- [ ] Program w tle nie dodaje opóźnienia do osi, bo nie stoi na ich drodze.

## 7. Ryzyka i braki

| Co | Skutek | Wyjście |
| --- | --- | --- |
| Zapis profilu w myszy sprawdzony tylko na udawanej pamięci | prawdziwa mysz może zachować się inaczej | kopia na dysku, sprawdzenie i cofnięcie zapisu |
| Krzyżaka filtr nie ukryje | gra widzi go obok przypisanej akcji | odłącz go w ustawieniach gry |
| Filtr, krzywe i odczyt innych urządzeń nie mają oficjalnego opisu | aktualizacja G HUB może coś zmienić | używamy tylko najprostszych komend i sprawdzamy odpowiedzi |
| Odinstalowanie G HUB może usunąć bibliotekę FFB i sterownik trybu PS4 | brak siły w grach | G HUB zostaje na dysku, tylko nie działa |

Bez zamiennika zostają aktualizacje oprogramowania urządzeń (trzeba ręcznie uruchomić G HUB), profile
społeczności z chmury Logitecha, klawisz MR, tryb gry klawiatury i profile w pamięci klawiatur.

## 8. Co zostało do sprawdzenia

1. Pedały i przyciski na żywo: każdy powinien poruszyć pasek albo zapalić kropkę w oknie.
2. Przepięcie kabla przy działającym silniku: kierownica ma sama wyjść z trybu PS4.
3. Siła i diody w prawdziwej grze. Na dysku nie ma teraz żadnej z trzech.
4. Start Windows z wyłączonym autostartem G HUB.
5. Krzywe pedałów, bo wymagają ich wciśnięcia.
6. Każde urządzenie inne niż G29.

## Źródła

- [new-lg4ff](https://github.com/berarma/new-lg4ff) i [sterownik w jądrze Linuksa](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-lg4ff.c):
  polecenia zakresu, diod, sprężyny i sił. Licencja GPL, więc korzystam z opisu protokołu, a kod piszę od zera.
- [lib-g29](https://docs.rs/crate/lib-g29/latest): układ 12-bajtowego raportu osi i przycisków.
- [IDirectInputEffectDriver](https://learn.microsoft.com/en-us/windows/win32/api/dinputd/nn-dinputd-idirectinputeffectdriver): jak DirectInput wczytuje sterownik FFB.
- [Pamięć współdzielona AC EVO](https://github.com/albertowd/live-telemetry-evo/blob/develop/docs/SHARED_MEMORY.md), [struktury AC](https://github.com/Istarlabs/istar-acdata), [telemetria ETS2](https://github.com/RenCloud/scs-sdk-plugin).
- Ten komputer: rejestr, historia USB, baza ustawień G HUB, pliki sterowników.
