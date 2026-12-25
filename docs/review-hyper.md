# HyperNgine — przegląd i weryfikacja

Katalog obejmuje **58 wariantów i 52 nazwy**. Kilka wersji tego samego modelu korzysta z innych kontrolerów lub zależy od wersji firmware. Źródłowy projekt deklarował próbę na fizycznym QuadCast 2. Poniższe sprawdzenia wykonano bez wysyłania poleceń do sprzętu.

## Usunięte problemy

- **Błędne wyciszenie i stan baterii.** Parser dopełniał ucięte raporty zerami. Zero mogło oznaczać odciszenie lub rozładowanie. Dekodery wymagają teraz obecności potrzebnych pól. Ikona nie odciszy Windows przy sprzętowej blokadzie i pomija uśpione słuchawki.
- **Nieprawidłowe DPI.** Profil INI dopuszczał 26 000 DPI również dla myszy z limitem 12 000 lub 16 000. W jednym z protokołów wartość 260 po konwersji do bajtu stawała się 4. Wczytywanie ustawień i tworzenie pakietów sprawdzają zakres, krok i częstotliwość. Kod odrzuca też nieobsługiwane czasy wyłączenia.
- **Praca w tle.** Przełączenie na kabel potrafiło zostawić wątek zablokowany na odbiorniku. Wątek sprawdza zamknięcie również przy braku raportów. W trybie fabrycznym nie startuje wątek LED. Powtarzające się raporty nie wymagają przerysowania. Integracja nie zmienia [globalnych ustawień hidapi](https://docs.rs/hidapi/latest/hidapi/struct.HidApi.html#method.disable_device_discovery).
- **Odłączanie i ponowne wykrywanie.** Zwalnianie [nasłuchu HID](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_unregister_notification) następuje poza callbackiem. Błąd pobrania listy nie usuwa aktywnych połączeń. Dopasowanie wymaga pełnych pól identyfikatora. Wersja firmware jest ponownie sprawdzana po błędzie odczytu. Audio reaguje na [zdarzenia Windows](https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nn-mmdeviceapi-immnotificationclient), także bez przepięcia USB. Wyczerpanie krótkiego okresu ponowień kończy regularne wyszukiwanie brakującego mikrofonu.
- **Ustawienia.** Hub i samodzielny panel używają tego samego pliku `hyperngine.ini` przy plikach wykonywalnych. Zapis następuje przez podmianę pliku tymczasowego. Zakończenie lub zmiana podłączenia wymusza zapis oczekujących zmian. Autostart wskazuje `hyperngine.exe --tray`.

## Porównanie ze źródłami publicznymi

| Grupa | Zakres porównania |
|---|---|
| Klawiatury, myszy i podkładki | 26 par VID i PID jest zgodnych z kartami w [Plug and Tux](https://plugandtux.com/hyperx/). Obejmują Alloy Elite RGB, Elite 2, FPS RGB, Origins, Origins Core, 60, 65, Pulsefire Core, Dart, FPS Pro, Haste, Raid, Surge, Mat RGB oraz FURY Ultra. [USB ID Repository](https://usb-ids.gowdy.us/read/UD/0951) również potwierdza Raid 0951:16e4. Zgodność identyfikatorów nie potwierdza numerów kolekcji HID ani mapowania diod. |
| Czułość myszy | Producent podaje maksymalnie 12 000 DPI dla [Haste 2 Core Wireless](https://supportcenter.hyperx.com/categories/pulsefire-haste-2-core-wireless/6a6b97612031073c379a8fe0) i [Fuse Wireless](https://hyperx.com/products/hyperx-pulsefire-fuse-wireless-gaming-mouse), a 26 000 DPI dla [Haste 2 i Haste 2 Wireless](https://hyperx.com/blogs/press/hyperx-now-shipping-pulsefire-haste-2-wired-and-wireless-gaming-mice), [Haste 2 Pro](https://supportcenter.hyperx.com/th_TH/articles/pulsefire-haste-2-pro/hyperx-pulsefire-haste-2-pro-dpi-presets/68d690af1498c079f6b10596) oraz [Saga Pro](https://supportcenter.hyperx.com/categories/pulsefire-saga-pro/68d68c75330ea216dfab76ec?page=1). W panelu można wybrać do 1000 Hz. Wyższych trybów sprzętowych nie włączamy bez potwierdzonego formatu raportu. |
| Mikrofon | [QuadCast 2 S](https://hyperx.com/products/hyperx-quadcast-2-s-usb-microphone) ma cztery charakterystyki zgodne z katalogiem. Dokumentacja producenta nie przesądza o ich numeracji w protokole. |
| Słuchawki | Przewodowy [Cloud III](https://github.com/Sapd/HeadsetControl/issues/346) ma identyfikator 03f0:089d i raport odsłuchu 20 86. Dla [Cloud III Wireless](https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/277) opisano odbiorniki 03f0:05b7 i 03f0:0c9d. Odmiana 03f0:0fcc pozostaje poza katalogiem. |

## Sterowanie strefami

Lokalne efekty RGB korzystają z palet rdzenia. **Barwy wzoru** zachowują ustawienia starszych profili. **Dwa kolory** dzielą stałe światło na dwie części, przeplatają szczyty oddechu i płynnie zmieniają barwę fali oraz impulsów Biurka. **Gradient** biegnie przez cały układ diod. Jedna dioda przy stałym świetle może pokazać równą mieszankę, dlatego panel pomija wtedy podział na dwie barwy. Mikrofony jednobarwne zachowują wyłącznie sterowanie natężeniem.

W obu nowych paletach drugi kolor jest wspólny z drugą strefą starszego profilu. Jasność każdej strefy skaluje wynik po wyznaczeniu barwy. Tło animacji pozostaje niezależne. Plik INI zapisuje wybór jako `tint=dual` lub `tint=gradient`. Brak wpisu przywraca oryginalną paletę.

Tryb **Dwie strefy** korzysta z istniejących [opisów kontrolerów](../integrations/hyper/src/models.rs) i [map diod](../integrations/hyper/src/layouts.rs). Zmienia wyłącznie kolory w dotychczasowych raportach. Nie zapisuje profilu w pamięci urządzenia. Pozycje 0–127 należą do pierwszej strefy, 128–255 do drugiej. Mikrofony dzielimy pionowo na górę i dół, klawiatury poziomo na lewą i prawą część. W pozostałych modelach strefy określa kierunek przebiegu fali na urządzeniu.

Testy sprawdzają oba czerwone kanały QuadCast 2, położenie początku i końca każdej z 12 kolumn QuadCast 2 S, wyciszanie, animację DuoCast przy wyłączonej pierwszej strefie, powrót ze wspólnego RGB i wczytanie ustawień z pliku. To weryfikacja obliczeń i treści pakietów bez zapisu do fizycznego sprzętu.

## Co sprawdzić na urządzeniach

Po testach jednostkowych sprawdzić nagranie przy sprzętowym wyciszeniu i wyciszeniu w Windows, odłączenie odbiornika w trakcie zmiany ustawień, przełączenie myszy między kablem i radiem oraz wznowienie po uśpieniu. Warto osobno sprawdzić dwa identyczne egzemplarze. Myszy, klawiatury i podkładki mają osobne profile według identyfikatora USB. Mikrofony i słuchawki tego samego modelu nadal korzystają z jednego profilu, ponieważ Windows osobno identyfikuje urządzenia audio.
