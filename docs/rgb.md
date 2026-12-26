# Podświetlenie przez OpenRGB na Windows

## Kiedy świecą diody

Dotyczy to GigaNgine, GainNgnie, RazeNGine, AsuNgine, MystNgine i CoolNgine. Odczyt modelu i telemetrii działa bez OpenRGB. Światła łączą się same po pierwszym skanie, jeśli wykrył on sprzęt danej marki. Każda marka to osobna rodzina detektorów i osobna sesja. Nic nie trzeba klikać, a strona urządzenia wygląda tak samo jak w pozostałych integracjach.

| Co jest w systemie | Co robi hub |
|---|---|
| OpenRGB nie działa, pakiet jest gotowy | Uruchamia własny serwer z detektorami tej rodziny |
| Brak pakietu | Niczego nie pobiera. Strona pokazuje **Zainstaluj OpenRGB**, a po instalacji łączy się sama |
| Działa OpenRGB użytkownika i widzi tę rodzinę | Dołącza do jego serwera SDK na porcie `6742` |
| Działa OpenRGB użytkownika, ale tej rodziny nie widzi | Uruchamia obok własny serwer tylko dla niej, na innym porcie |
| Działa OpenRGB użytkownika bez serwera SDK | Czeka i prosi o włączenie serwera, bo nie wiadomo, czym tamten program steruje |

Kolor każdego urządzenia pochodzi z pierwszego dostępnego źródła: gry lub SDK, wspólnego RGB, wyglądu zapisanego dla tego urządzenia. Bez żadnego z nich hub niczego nie wysyła. Płyta, karta i pamięć biorą udział we wspólnym RGB po zaznaczeniu **Dołącz podzespoły PC**, jeśli widać je na mapie 2D.

## OpenRGB użytkownika

Hub sprawdza, czy na porcie `6742` nasłuchuje proces `OpenRGB.exe`, i odrzuca inne programy. W dołączonej sesji nie uruchamia wykrywania, nie zmienia rozmiarów stref, niczego nie zapisuje w urządzeniach i nie zamyka serwera. Gdy przestaje świecić, przywraca efekt sprzed pierwszej klatki. Pomija kontrolery SteelSeries, Logitech i HyperX, bo tymi markami steruje bezpośrednio.

Dwa serwery nie mogą sterować jednym urządzeniem. Pilnują tego następujące zasady:

- Rodzina uchodzi za nieobecną dopiero wtedy, gdy lista serwera nie zmienia się przez 10 sekund.
- Własny serwer włącza detektory jednej rodziny. Listy rodzin są rozłączne.
- Obok działającego OpenRGB wyłączone są detektory magistrali systemowej: płyty przez SMBus, SuperIO i pamięć RAM. W [OpenRGB 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/DetectionManager.cpp) jeden włączony detektor pamięci wystarcza, żeby program odpytał wszystkie gniazda. Zostają urządzenia USB i osobne magistrale kart graficznych.
- Po starcie i co kilka sekund hub porównuje położenie kontrolerów oraz egzemplarze USB z listą użytkownika. Kontroler o niezrozumiałym opisie albo karta bez adresu należą do użytkownika.
- Gdy jego OpenRGB zobaczy tę rodzinę później, hub zamyka swój serwer i dołącza. Po trzech takich zmianach już nie wraca do własnego.
- Gdy OpenRGB użytkownika uruchomi się po hubie, własny serwer zamyka się od razu. Podział ustalany jest wtedy od nowa.

Jeśli serwer nie wystartuje albo przestanie odpowiadać, hub próbuje ponownie po 5, 30 i 120 sekundach. Potem czeka na **Spróbuj ponownie**, bo każdy start może zresetować światła.

## Własny serwer

1. [package.rs](../core/runtime/src/openrgb/package.rs) sprawdza kopię w `%LOCALAPPDATA%\NGineHub\OpenRGB-1.1-x64`. Po kliknięciu **Zainstaluj OpenRGB** pobiera [oficjalne wydanie portable](https://openrgb.org/releases.html) z Codeberg. ZIP ma 22 019 605 bajtów. W kodzie zapisano SHA-256 archiwum oraz kompletu rozpakowanych plików. Sumy obliczono podczas przygotowania integracji. Przed zmianą wydania trzeba zweryfikować nowy pakiet i listę detektorów. Serwer nie jest częścią instalatora NGineHub.
2. [managed.rs](../core/runtime/src/openrgb/managed.rs) rezerwuje wolny port na `127.0.0.1` i zwalnia go tuż przed uruchomieniem serwera. Przed wysłaniem pierwszego pakietu na każdym połączeniu [sprawdza w Windows](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable) właściciela połączenia TCP. Jeśli PID po stronie serwera różni się od PID uruchomionego procesu, połączenie zostaje odrzucone. SDK nie uwierzytelnia innych programów lokalnych, które mogłyby połączyć się z tym samym serwerem.
3. Hub uruchamia proces bez okna, ze zwykłymi uprawnieniami i osobnym profilem tymczasowym. Nie kopiuje wtyczek ani plików z ustawieniami użytkownika. Proces kończy się razem z programem albo po odłączeniu sprzętu tej rodziny. [Windows Job Object](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) ogranicza ryzyko pozostawienia procesu po awarii.
4. [OpenRGB otwiera port przed skanowaniem](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/ResourceManager.cpp#L1239-1254). Klient czeka na stabilną listę kontrolerów. Na pustą listę daje osiem sekund, a na cały rozruch do 25 sekund. W SDK w wersji 5 zdarzenie zakończenia skanowania jest niedostępne, więc szczególnie wolny sprzęt może wymagać odświeżenia.
5. [Klient SDK](../core/runtime/src/openrgb.rs) sprawdza tożsamość wybranego urządzenia i tryb obsługujący kolory poszczególnych diod. Pierwszą wysłaną klatkę porównuje z buforem serwera. Dla animacji utrzymuje jedno połączenie i sprawdza kontroler przed każdą klatką. Zmiana listy przerywa strumień. Gdy inny program wybierze w kontrolerze własny efekt, hub zostawia go do czasu zmiany wyglądu urządzenia albo wspólnego RGB. Potwierdzenie bufora nie gwarantuje fizycznej reakcji diod.

## Zakres detekcji

[Listę nazw](../core/runtime/src/openrgb/detectors.txt) przygotowano na podstawie rejestracji detektorów [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers). Dosłowny zapis `\x20` oznacza końcową spację w jednym z kluczy. Serwer uruchamiany przez hub ma włączone detektory jednej rodziny: RGB Fusion i kart GIGABYTE, kart Palit i Gainward, Razer, ASUS, MSI albo Cooler Master. Obejmuje to także starsze karty Palit GTX 10xx i peryferia AORUS. Detektor SuperIO działa tylko na dwóch [obsługiwanych płytach](review-gigabyte.md#dodatkowe-modele). Detektory płyt MSI wymagają płyty MSI, a część z nich także [znanego modelu](review-msi.md#bezpieczeństwo-płyt-głównych).

Filtr nazw ogranicza skanowanie. Nie izoluje sprzętu przed samą enumeracją magistrali i procedurami inicjalizacji OpenRGB. [Detekcja](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/DetectionManager.cpp) może aktywować brakujące w konfiguracji detektory. [Sterownik GIGABYTE USB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/GigabyteRGBFusion2USBController.cpp#L79-94) przy wykryciu może zresetować stan kontrolera. Jeśli diody należą do innej aplikacji, najpierw zakończ w niej sterowanie.

## Efekty i układ diod

Kontrolery OpenRGB mają te same efekty, podgląd i opcje co klawiatury i myszy z własnym protokołem. Wygląd zapisuje się osobno dla każdego urządzenia i wraca po starcie programu. Kolor testowy ze starszej wersji zostaje raz przeniesiony do tego zapisu.

Macierz SDK wyznacza pozycje diod, jeśli kontroler ją udostępnia. Bez macierzy każda strefa zajmuje osobny rząd, więc efekt przebiega przez wszystkie złącza płyty jednocześnie. Diody z jednej strefy leżą w kolejności SDK wzdłuż dłuższej osi urządzenia. Rzeczywista kolejność na przewodach ARGB może się różnić.

## Wbudowane efekty

GigaNgine, GainNgnie, MystNgine i CoolNgine pokazują też efekty działające w samym kontrolerze. Klient używa [SDK w wersji 5](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Documentation/OpenRGBSDK.md). Jasność i zapis trybu istnieją od wersji 3. Wersja 6 zmienia numerację urządzeń, więc hub jej nie negocjuje.

1. Hub szuka kontrolera o tym samym producencie, nazwie, położeniu, typie i liczbie diod. Dwa identyczne opisy blokują zapis.
2. Jeśli efekt się różni, wysyła `UPDATEMODE`. Wartości przycina do zakresu z opisu, bo serwer odrzuca inne bez komunikatu. Efekty korzystające z bufora diod dostają też `UPDATELEDS`.
3. Czeka 300 ms, odczytuje opis i porównuje tryb oraz kolory. Różnica kończy operację błędem, bez zapisu.
4. `SAVEMODE` wysyła tylko po kliknięciu i tylko dla trybu z flagą ręcznego zapisu `0x100`. Efekt zapisany już w tej sesji nie jest zapisywany ponownie.

W sesji z OpenRGB użytkownika efekt można zmienić, ale hub go nie zapisuje. Klatki animacji i zmiana efektu mają jedną blokadę, więc zapis nie utrwali przypadkowej klatki. Kontroler bez kolorów poszczególnych diod ma tylko listę efektów. Odczyt pochodzi z bufora serwera i po nowym skanie może pokazać wartości domyślne zamiast zapisanych w urządzeniu.

## Rozmiary złączy ARGB

[Jednokierunkowa magistrala ARGB](https://openrgb.org/resize.html) nie raportuje długości łańcucha. Dla płyt GIGABYTE i MSI na USB oraz dwóch kontrolerów ARGB Cooler Master [zones.rs](../core/runtime/src/openrgb/zones.rs) odczytuje liczby LED z `%APPDATA%\OpenRGB\Configuration.json` lub, gdy go nie ma, ze starszego `sizes.ors`. Rozpoznaje złącza `D_LED` i `ARGB_V2`, także ze wspólną nazwą, w MSI `JRAINBOW`, `JCORSAIR`, `JAF` i `JARGB`, a w Cooler Master `Addressable RGB Header`. Wymaga zgodności producenta, typu, modelu, ścieżki HID i numeru złącza. Pomija zdublowane wpisy, pliki większe niż 1 MiB i liczby wykraczające poza zakres kontrolera. Odtwarza wyłącznie rozmiar pustego złącza w prywatnej sesji, bez zapisu do oryginalnego profilu. Bez danych o długości nie zgaduje liczby diod. Nieskonfigurowane wyjście może pozostać ciemne.

## Sterownik tylko po zgodzie

[PawnIO](https://pawnio.eu/) jest opcjonalnym sterownikiem jądra Windows. Nie jest potrzebny do odczytu telemetrii NVIDIA ani do sterowania przez HID USB. Może być potrzebny do SMBus na starszej płycie. GigaNgine pomija tę propozycję po rozpoznaniu kontrolera USB RGB Fusion. Brak wyniku może również oznaczać nieobsługiwany model.

- Zgoda dotyczy jednej próby. **Nie teraz** oraz Escape zamykają okno. Dopiero **Zgadzam się, zainstaluj** uruchamia pobranie z [oficjalnego wydania 2.2.0](https://github.com/namazso/PawnIO.Setup/releases/tag/2.2.0).
- [Moduł Windows](../core/runtime/src/openrgb/pawnio.rs) sprawdza rozmiar, SHA-256 i podpis Authenticode. Po akceptacji UAC instalator działa automatycznie. Hub sprawdza kod wyjścia i rejestrację sterownika. Nie usuwa sterownika przy odinstalowaniu aplikacji.
- [Uprawnienia urządzenia PawnIO](https://github.com/namazso/PawnIO/blob/master/PawnIO/PawnIO.inf.in) mogą uniemożliwić zwykłemu procesowi dostęp do SMBus. Hub nie podnosi uprawnień pobranej kopii portable. Instalacja sterownika nie gwarantuje zgodności płyty.

## Kontrola bez wysyłania ustawień

Testy zwykłe korzystają z lokalnych atrap protokołu. Dodatkowe testy można uruchomić przy dostępności odpowiednich plików opisanych w kodzie. Test `real_server_without_hardware` uruchamia serwer z `--nodetect`. Test `official_archive_roundtrip` weryfikuje prawdziwy ZIP i lokalną kopię. Test `verify_local_release_without_installation` korzysta z pliku wskazanego przez `NGINE_PAWNIO_SETUP` i nie uruchamia instalatora. Żaden z tych wyników nie potwierdza działania RGB na konkretnej rewizji sprzętu.

Na Windows sprawdzono start zweryfikowanego OpenRGB 1.1 bez wykrywania sprzętu, niezależny port, zgodność PID, odczyt pustej listy i zakończenie własnego procesu. Do powtórzenia tej próby po wypakowaniu oficjalnego ZIP-a do `target/openrgb-package` służy polecenie `cargo test -p ngine-core --locked --lib openrgb::managed::tests -- --include-ignored`. Jeśli środowisko blokuje `GetExtendedTcpTable`, kontrola PID nie powiedzie się i aplikacja przerwie połączenie przed wysłaniem danych.

## Obraz

**Wspólne RGB → Efekty → Obraz** pozwala wybrać plik albo główny ekran Windows. Kolor jest próbkowany w miejscu diody na mapie 2D. Przebieg trasy, jasność, intensywność, paleta i tło działają także przy tym efekcie.

- Pliki PNG, JPEG, BMP i GIF do 32 MiB i 16 777 216 pikseli, maksymalnie 8192 na każdej osi. Limit animacji wynosi 300 klatek i 160 milionów pikseli przed zmniejszeniem. Klatki są zapętlone z czasami zapisanymi w GIF-ie, minimalnie 20 ms. Tempo 40% odpowiada prędkości źródła. Podgląd w edytorze zwalnia animację niezależnie od sprzętu.
- Po zastosowaniu edytor zapisuje tylko zmniejszoną kopię w `%LOCALAPPDATA%\NGineHub\rgb-image-*.bin`. Ustawienia zawierają numer wersji obrazu. Usunięcie pliku źródłowego nie usuwa tej kopii. Możesz ją zastąpić, stosując inny plik. Każda klatka ma 64 × 36 pikseli RGBA i czterobajtowy czas trwania. [Odczyt i skalowanie](../core/ui/src/preferences/media.rs) odbywają się poza pętlą sprzętową.
- **Ekran główny** wymaga zastosowania profilu. [Próbkowanie w Windows](../core/runtime/src/desk/media/screen.rs) korzysta z [funkcji StretchBlt](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-stretchblt) i [bufora DIB](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-createdibsection). Na proces przypada jeden wątek pobierający do 12 próbek na sekundę. Bez zapotrzebowania czeka. Obraz pulpitu nie jest zapisywany. Niektóre gry pełnoekranowe i chronione treści mogą zwrócić czarne piksele.
