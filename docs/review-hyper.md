# HyperNgine — przegląd i weryfikacja

Katalog obejmuje **65 wariantów i 57 nazw**. Kilka wersji tego samego modelu korzysta z innych kontrolerów lub zależy od wersji firmware. Źródłowy projekt deklarował próbę na fizycznym QuadCast 2. Poniższe sprawdzenia wykonano bez wysyłania poleceń do sprzętu.

## Usunięte problemy

- **Błędne wyciszenie i stan baterii.** Parser dopełniał ucięte raporty zerami. Zero mogło oznaczać odciszenie lub rozładowanie. Dekodery wymagają teraz obecności potrzebnych pól. Ikona nie odciszy Windows przy sprzętowej blokadzie i pomija uśpione słuchawki.
- **Nieprawidłowe DPI.** Profil INI dopuszczał 26 000 DPI również dla myszy z limitem 12 000 lub 16 000. W jednym z protokołów wartość 260 po konwersji do bajtu stawała się 4. Wczytywanie ustawień i tworzenie pakietów sprawdzają zakres, krok i częstotliwość. Kod odrzuca też nieobsługiwane czasy wyłączenia.
- **Praca w tle.** Przełączenie na kabel potrafiło zostawić wątek zablokowany na odbiorniku. Wątek sprawdza zamknięcie również przy braku raportów. W trybie fabrycznym nie startuje wątek LED. Powtarzające się raporty nie wymagają przerysowania. Integracja nie zmienia [globalnych ustawień hidapi](https://docs.rs/hidapi/latest/hidapi/struct.HidApi.html#method.disable_device_discovery).
- **Odłączanie i ponowne wykrywanie.** Zwalnianie [nasłuchu HID](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_unregister_notification) następuje poza callbackiem. Błąd pobrania listy nie usuwa aktywnych połączeń. Dopasowanie wymaga pełnych pól identyfikatora. Wersja firmware jest ponownie sprawdzana po błędzie odczytu. Audio reaguje na [zdarzenia Windows](https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nn-mmdeviceapi-immnotificationclient), także bez przepięcia USB. Wyczerpanie krótkiego okresu ponowień kończy regularne wyszukiwanie brakującego mikrofonu.
- **Ustawienia.** Hub i samodzielny panel używają tego samego pliku `hyperngine.ini` przy plikach wykonywalnych. Zapis następuje przez podmianę pliku tymczasowego. Zakończenie lub zmiana podłączenia wymusza zapis oczekujących zmian. Autostart wskazuje `hyperngine.exe --tray`.

## Co zostaje w urządzeniu

Panel korzysta ze wspólnego modelu ustawień. Zapis do pamięci następuje dopiero po kliknięciu **Zapisz**, a podgląd świateł na żywo nigdy jej nie dotyka. Wartości, których urządzenie nie umie podać, program pamięta w `hyperngine.ini` (wpisy `kept.*`) i zaznacza to w panelu.

| Urządzenie | Zapis w urządzeniu | Odczyt i potwierdzenie | Źródło |
|---|---|---|---|
| Pulsefire Haste Wireless | pięć poziomów DPI z kolorami, częstotliwość, wysokość odrywania, próg baterii, światło | wszystko poza światłem | [haste-control](https://raw.githubusercontent.com/okms/haste-control/main/docs/PROTOCOL.md) |
| Pulsefire Dart 0951:16e1, 16e2 | poziomy DPI z kolorami, częstotliwość, próg baterii, światło | brak, panel pokazuje ostatni zapis | [opis protokołu Dart](https://raw.githubusercontent.com/santeri3700/hyperx_pulsefire_dart_reverse_engineering/main/protocol/index.md) |
| Pulsefire Haste 2 Wireless (odbiornik 03f0:0f98) | poziomy DPI z kolorami, częstotliwość, sensor, stałe światło | DPI i częstotliwość z odczytu, reszta przez potwierdzenia | [haste2-control](https://raw.githubusercontent.com/setLore/haste2-control/main/docs/PROTOCOL.md) |
| Pulsefire Saga Pro | poziomy DPI z kolorami, do 4000 Hz, światło | DPI i częstotliwość z odczytu, reszta przez potwierdzenia | [pulsefire-saga-pro-control](https://raw.githubusercontent.com/Alexandru-Botez/pulsefire-saga-pro-control/main/saga_pro/device/protocol.py) |
| DuoCast | światło, a przez osobny układ także charakterystyka, wyciszenie, filtr i odsłuch | światło przez potwierdzenia, reszta z odczytu | [duocast-colors](https://raw.githubusercontent.com/edarias/duocast-colors/main/docs/PROTOCOL.md) |
| QuadCast S | światło | brak | [OpenRGB](https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/master/Controllers/HyperXMicrophoneController/HyperXMicrophoneController.cpp) |
| QuadCast 2 S | stałe światło | potwierdzenia | [OpenRGB](https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/master/Controllers/HyperXMicrophoneV2Controller/HyperXMicrophoneV2Controller.cpp) |
| Alloy FPS RGB | trzy profile ze stałym światłem | numer profilu z odczytu | [keyglow](https://raw.githubusercontent.com/sebastiansperandio/keyglow/main/docs/PROTOCOL.md) |
| Alloy Origins | trzy profile: światło, jasność, tryb gry, blokada Alt+Tab i Alt+F4 | wszystko poza obrazem | [ngenuity-for-linux](https://raw.githubusercontent.com/DanielFreitasDev/ngenuity-for-linux/main/docs/PROTOCOL.md) |
| Alloy MKW100 | efekt, kolor, jasność, szybkość, kierunek | pełny odczyt | [MKW100-Editor](https://raw.githubusercontent.com/TROALINISM/MKW100-Editor/main/docs/PROTOCOL.md) |
| Cloud Alpha 2 Wireless (stacja) | odsłuch, balans gry i rozmowy, brzmienie, kolory sześciu klawiszy | dźwięk z odczytu, kolory przez potwierdzenia | [omarchy-hyperx-alpha2-dock](https://raw.githubusercontent.com/takatakatakatak/omarchy-hyperx-alpha2-dock/main/PROTOCOL.md) |

Pozostałe słuchawki, SoloCast i QuadCast 2 przyjmują zmiany od razu, ale żadne źródło nie mówi, że przetrwają one odłączenie. Panel pisze wtedy, że ustawienia obowiązują do odłączenia. Myszy bez opisanej pamięci dostają jeden poziom DPI po każdym podłączeniu, tak jak dotąd.

**Alloy MKW100** kasuje i nagrywa pamięć przy każdym zapisie, a przerwany zapis potrafi zatrzymać pisanie do ponownego podłączenia. Program najpierw odczytuje całość, zmienia tylko wybrany efekt, nie zapisuje niczego bez zmian i zawsze kończy rozpoczęty przekaz. Po odmowie klawiatury nie wysyła danych. Klawiatura nie ma efektów na żywo ani wspólnego RGB.

## Dodane modele i ustawienia

| Identyfikator | Model | Zakres | Źródło |
|---|---|---|---|
| 03f0:08be | Cloud Alpha 2 Wireless, stacja | pierścień na żywo, bateria, ustawienia stacji | jak wyżej |
| 03f0:02cc | Cloud III S Wireless, druga wersja odbiornika | jak 03f0:06be | [cloud3s-web-control](https://raw.githubusercontent.com/Tomlacko/cloud3s-web-control/main/docs/PROTOCOL.md) |
| 03f0:03cc | Cloud III z 2026 roku, na kablu | tylko odsłuch, bez odczytu | [HeadsetControl](https://raw.githubusercontent.com/Sapd/HeadsetControl/master/lib/devices/hyperx_cloud_3.hpp) |
| 0951:1749 | Cloud Flight Wireless | bateria i przełącznik mikrofonu | [HyperHeadset](https://raw.githubusercontent.com/LennardKittner/HyperHeadset/main/src/devices/cloud_flight_wireless.rs) |
| 0951:16ed | Cloud Alpha S | odsłuch z odczytem | [HeadsetControl](https://raw.githubusercontent.com/Sapd/HeadsetControl/master/lib/devices/hyperx_cloud_alpha_s.hpp) |
| 03f0:08c2 | Eve 1800 | dziesięć stref na żywo | [OpenRGB](https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/master/Controllers/HyperXKeyboardController/HyperXEve1800Controller/HyperXEve1800Controller.cpp) |
| 03f0:0cc2 | Origins 2 65 | 74 diody na żywo | [OpenRGB](https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/master/Controllers/HyperXKeyboardController/HyperXOrigins2_65Controller/HyperXOrigins2_65Controller.cpp) |
| 03f0:0b8f | Alloy MKW100 | zapisane światło | jak wyżej |

Cloud III S ma teraz korektor z dziesięcioma pasmami i komunikaty głosowe, Cloud Alpha Wireless [komunikaty głosowe](https://raw.githubusercontent.com/LennardKittner/HyperHeadset/main/src/devices/cloud_alpha_wireless.rs), a Cloud II Core Wireless [bramkę szumów](https://raw.githubusercontent.com/LennardKittner/HyperHeadset/main/src/devices/cloud_ii_core_wireless.rs).

Źródła 03cc i 1749 nie podają numeru kolekcji HID w Windows. Przyjmujemy taki sam jak w siostrzanych wersjach. Jeśli jest inny, program rozpozna słuchawki, ale nie wyśle im żadnego polecenia.

## Czego świadomie nie ma

- **Poziom odsłuchu** poza stacją Cloud Alpha 2. Źródła nie podają pewnego zakresu wartości.
- **Pulsefire Dart 03f0:068e i 088e, Cloud Alpha S 03f0:0c91, Haste 2 Wireless na kablu.** Źródła nie obejmują tych wersji, więc zostają przy dotychczasowych możliwościach.
- **Animacje w QuadCast 2 S i Alloy FPS RGB.** Potwierdzony jest tylko zapis stałego światła.
- **Makra i przypisania klawiszy.** Zmieniają mapę klawiszy, której część urządzeń nie pozwala odczytać.
- **03f0:05bf i 07bf** to tryb aktualizacji Saga Pro. Pozostają zablokowane.
- Program nigdy nie wysyła `A0`, `A1`, `DF AA 00`, `10 02` do stacji ani `66 1E`. Testowe urządzenie przerywa test, gdy zapis do pamięci zacznie się od któregoś z tych kodów.

## Porównanie ze źródłami publicznymi

| Grupa | Zakres porównania |
|---|---|
| Klawiatury, myszy i podkładki | 26 par VID i PID jest zgodnych z kartami w [Plug and Tux](https://plugandtux.com/hyperx/). Obejmują Alloy Elite RGB, Elite 2, FPS RGB, Origins, Origins Core, 60, 65, Pulsefire Core, Dart, FPS Pro, Haste, Raid, Surge, Mat RGB oraz FURY Ultra. [USB ID Repository](https://usb-ids.gowdy.us/read/UD/0951) również potwierdza Raid 0951:16e4. Zgodność identyfikatorów nie potwierdza numerów kolekcji HID ani mapowania diod. |
| Czułość myszy | Producent podaje maksymalnie 12 000 DPI dla [Haste 2 Core Wireless](https://supportcenter.hyperx.com/categories/pulsefire-haste-2-core-wireless/6a6b97612031073c379a8fe0) i [Fuse Wireless](https://hyperx.com/products/hyperx-pulsefire-fuse-wireless-gaming-mouse), a 26 000 DPI dla [Haste 2 i Haste 2 Wireless](https://hyperx.com/blogs/press/hyperx-now-shipping-pulsefire-haste-2-wired-and-wireless-gaming-mice), [Haste 2 Pro](https://supportcenter.hyperx.com/th_TH/articles/pulsefire-haste-2-pro/hyperx-pulsefire-haste-2-pro-dpi-presets/68d690af1498c079f6b10596) oraz [Saga Pro](https://supportcenter.hyperx.com/categories/pulsefire-saga-pro/68d68c75330ea216dfab76ec?page=1). Częstotliwości 2000 i 4000 Hz są dostępne tylko w Saga Pro, bo tylko dla niej znamy potwierdzony format raportu. |
| Mikrofon | [QuadCast 2 S](https://hyperx.com/products/hyperx-quadcast-2-s-usb-microphone) ma cztery charakterystyki zgodne z katalogiem. Dokumentacja producenta nie przesądza o ich numeracji w protokole. |
| Słuchawki | Przewodowy [Cloud III](https://github.com/Sapd/HeadsetControl/issues/346) ma identyfikator 03f0:089d i raport odsłuchu 20 86. Dla [Cloud III Wireless](https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/277) opisano odbiorniki 03f0:05b7 i 03f0:0c9d. Odmiana 03f0:0fcc pozostaje poza katalogiem. |

## Sterowanie strefami

Lokalne efekty RGB korzystają z palet rdzenia. **Barwy wzoru** zachowują ustawienia starszych profili. **Dwa kolory** dzielą stałe światło na dwie części, przeplatają szczyty oddechu i płynnie zmieniają barwę fali oraz impulsów Biurka. **Gradient** biegnie przez cały układ diod. Jedna dioda przy stałym świetle może pokazać równą mieszankę, dlatego panel pomija wtedy podział na dwie barwy. Mikrofony jednobarwne zachowują wyłącznie sterowanie natężeniem.

W obu nowych paletach drugi kolor jest wspólny z drugą strefą starszego profilu. Jasność każdej strefy skaluje wynik po wyznaczeniu barwy. Tło animacji pozostaje niezależne. Plik INI zapisuje wybór jako `tint=dual` lub `tint=gradient`. Brak wpisu przywraca oryginalną paletę.

Tryb **Dwie strefy** korzysta z istniejących [opisów kontrolerów](../integrations/hyper/src/models.rs) i [map diod](../integrations/hyper/src/layouts.rs). Działa tylko na żywo i nie zapisuje niczego w pamięci urządzenia. Pozycje 0–127 należą do pierwszej strefy, 128–255 do drugiej. Mikrofony dzielimy pionowo na górę i dół, klawiatury poziomo na lewą i prawą część. W pozostałych modelach strefy określa kierunek przebiegu fali na urządzeniu.

Testy sprawdzają oba czerwone kanały QuadCast 2, położenie początku i końca każdej z 12 kolumn QuadCast 2 S, wyciszanie, animację DuoCast przy wyłączonej pierwszej strefie, powrót ze wspólnego RGB i wczytanie ustawień z pliku. To weryfikacja obliczeń i treści pakietów bez zapisu do fizycznego sprzętu.

## Co sprawdzić na urządzeniach

Żaden zapis do pamięci ani żaden z dodanych modeli nie był sprawdzony na sprzęcie. Najpierw warto zapisać i odczytać po ponownym podłączeniu DPI myszy oraz światło mikrofonów. Zapis w MKW100 najlepiej sprawdzać z drugą klawiaturą pod ręką.

Po testach jednostkowych sprawdzić nagranie przy sprzętowym wyciszeniu i wyciszeniu w Windows, odłączenie odbiornika w trakcie zmiany ustawień, przełączenie myszy między kablem i radiem oraz wznowienie po uśpieniu. Warto osobno sprawdzić dwa identyczne egzemplarze. Myszy, klawiatury i podkładki mają osobne profile według identyfikatora USB. Mikrofony i słuchawki tego samego modelu nadal korzystają z jednego profilu, ponieważ Windows osobno identyfikuje urządzenia audio.
