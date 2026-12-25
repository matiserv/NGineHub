# Podświetlenie GigaNgine, GainNgnie i RazeNGine na Windows

## Kiedy powstaje proces

Odczyt modelu i telemetrii działa bez OpenRGB. [Peryferia Razer](review-razer.md) mają osobne detektory USB. Dla nich wystarczy aktywna synchronizacja i obecność obsługiwanego urządzenia na mapie. Ręczne sterowanie podświetleniem uruchamia własną, zweryfikowaną kopię OpenRGB. W trybie wspólnym dla GigaNgine i GainNgnie hub uruchamia ją po zaznaczeniu **Dołącz podzespoły PC**, jeśli w zapisanym układzie 2D widać właściwy podzespół. Ukrycie elementu i zapisanie układu zatrzymuje wysyłanie do niego kolejnych klatek. Kontroler może zachować ostatnią klatkę. Przyciskiem **Ustaw tło** można przywrócić wybrany kolor bazowy. Nie używa portu `6742`, nie dołącza do innych serwerów i nie zamyka ich procesów.

GigaNgine, GainNgnie i RazeNGine widzą wynik jednej weryfikacji pakietu. Hub odświeża go po F5. **Wymagania** proponują przygotowanie tylko przy braku poprawnej kopii. Panel może odczytać istniejące strefy z sesji działającej dla danej rodziny. Samo otwarcie parametrów sprzętu bez działającej sesji nie rozpoczyna wykrywania. Dla modelu rozpoznawanego tylko przez USB hub ukrywa kartę podświetlenia i pomija uruchamianie sesji. W panelu całej integracji karta pozostaje dostępna, jeśli którekolwiek z jej urządzeń obsługuje RGB.

1. [package.rs](../core/runtime/src/openrgb/package.rs) sprawdza kopię w `%LOCALAPPDATA%\NGineHub\OpenRGB-1.1-x64`. Przy pierwszym użyciu lub wykryciu uszkodzenia pobiera [oficjalne wydanie portable](https://openrgb.org/releases.html) z Codeberg. ZIP ma 22 019 605 bajtów. W kodzie zapisano SHA-256 archiwum oraz kompletu rozpakowanych plików. Sumy obliczono podczas przygotowania integracji. Przed zmianą wydania trzeba zweryfikować nowy pakiet i listę detektorów. Serwer nie jest częścią instalatora NGineHub.
2. [managed.rs](../core/runtime/src/openrgb/managed.rs) rezerwuje wolny port na `127.0.0.1` i zwalnia go tuż przed uruchomieniem serwera. Przed wysłaniem pierwszego pakietu na każdym połączeniu [sprawdza w Windows](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable) właściciela połączenia TCP. Jeśli PID po stronie serwera różni się od PID uruchomionego procesu, połączenie zostaje odrzucone. SDK nie uwierzytelnia innych programów lokalnych, które mogłyby połączyć się z tym samym serwerem.
3. Hub uruchamia proces bez okna, ze zwykłymi uprawnieniami i osobnym profilem tymczasowym. Nie kopiuje wtyczek ani plików z ustawieniami użytkownika. Proces kończy się z zamknięciem sesji. [Windows Job Object](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) ogranicza ryzyko pozostawienia procesu po awarii.
4. [OpenRGB otwiera port przed skanowaniem](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/ResourceManager.cpp#L1239-1254). Klient czeka na stabilną listę kontrolerów. Na pustą listę daje osiem sekund, a na cały rozruch do 25 sekund. W SDK w wersji 5 zdarzenie zakończenia skanowania jest niedostępne, więc szczególnie wolny sprzęt może wymagać odświeżenia.
5. [Klient SDK](../core/runtime/src/openrgb.rs) sprawdza tożsamość wybranego urządzenia i tryb obsługujący kolory poszczególnych diod. Pierwszą wysłaną klatkę porównuje z buforem serwera. Dla animacji utrzymuje jedno połączenie i sprawdza kontroler przed każdą klatką. Zmiana listy lub przejęcie trybu przez inny program przerywa strumień. Potwierdzenie bufora nie gwarantuje fizycznej reakcji diod.

## Zakres detekcji

[Listę nazw](../core/runtime/src/openrgb/detectors.txt) przygotowano na podstawie rejestracji detektorów [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers). Dosłowny zapis `\x20` oznacza końcową spację w jednym z kluczy. Dla serwera uruchamianego przez hub włączamy odpowiednie detektory RGB Fusion i GPU GIGABYTE albo Palit i Gainward. Obejmuje to także starsze karty Palit GTX 10xx i peryferia AORUS. Detektor SuperIO działa tylko na dwóch [obsługiwanych płytach](review-gigabyte.md#dodatkowe-modele).

Filtr nazw ogranicza skanowanie. Nie izoluje sprzętu przed samą enumeracją magistrali i procedurami inicjalizacji OpenRGB. [Detekcja](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/DetectionManager.cpp) może aktywować brakujące w konfiguracji detektory. [Sterownik GIGABYTE USB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/GigabyteRGBFusion2USBController.cpp#L79-94) przy wykryciu może zresetować stan kontrolera. Jeśli diody należą do innej aplikacji, najpierw zakończ w niej sterowanie.

## Kolory stref i gradienty

Po połączeniu z kontrolerem otwórz **Podświetlenie**. Jeśli urządzenie raportuje kilka aktywnych stref, wybierz strefę po numerze, nazwie i liczbie diod. Możesz wysłać kolor wiodący lub przywrócić tło. **Gradient** przechodzi od koloru wiodącego do drugiego koloru, a **Gradient do tła** kończy się kolorem bazowym. Oba warianty korzystają z kolejności diod w SDK. Dla pojedynczej diody dostępne są tylko pełne kolory. Przy zmianie strefy hub odczytuje bieżącą klatkę z serwera, zachowuje pozostałe kolory i ponownie sprawdza położenie oraz długość strefy. Po odświeżeniu skanu sprawdź wybór strefy przed zapisem. Niepełna mapa stref pozwala sterować wyłącznie całym urządzeniem.

Wspólne RGB ma pierwszeństwo przed sterowaniem ręcznym. Macierz SDK wyznacza pozycje diod na mapie, jeśli kontroler ją udostępnia. Bez macierzy hub rozmieszcza diody w kolejności SDK wzdłuż dłuższej osi urządzenia. Rzeczywista kolejność na przewodach ARGB może się różnić. Pojedyncza dioda korzysta z koloru pośrodku urządzenia.

## Wbudowane efekty

GigaNgine i GainNgnie pokazują pod kolorami efekty działające w samym kontrolerze. Klient używa [SDK w wersji 5](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Documentation/OpenRGBSDK.md). Jasność i zapis trybu istnieją od wersji 3. Wersja 6 zmienia numerację urządzeń, więc hub jej nie negocjuje.

1. Hub szuka kontrolera o tym samym producencie, nazwie, położeniu, typie i liczbie diod. Dwa identyczne opisy blokują zapis.
2. Jeśli efekt się różni, wysyła `UPDATEMODE`. Wartości przycina do zakresu z opisu, bo serwer odrzuca inne bez komunikatu. Efekty korzystające z bufora diod dostają też `UPDATELEDS`.
3. Czeka 300 ms, odczytuje opis i porównuje tryb oraz kolory. Różnica kończy operację błędem, bez zapisu.
4. `SAVEMODE` wysyła tylko po kliknięciu i tylko dla trybu z flagą ręcznego zapisu `0x100`. Efekt zapisany już w tej sesji nie jest zapisywany ponownie.

Efektów nie da się zmieniać, gdy kontrolerem steruje wspólne RGB. Klatki animacji i zmiana efektu mają jedną blokadę, więc zapis nie utrwali przypadkowej klatki. Kontroler bez kolorów poszczególnych diod ma tylko listę efektów. Odczyt pochodzi z bufora serwera i po nowym skanie może pokazać wartości domyślne zamiast zapisanych w urządzeniu.

## Rozmiary złączy ARGB

[Jednokierunkowa magistrala ARGB](https://openrgb.org/resize.html) nie raportuje długości łańcucha. Dla płyt GIGABYTE USB [zones.rs](../core/runtime/src/openrgb/zones.rs) odczytuje liczby LED z `%APPDATA%\OpenRGB\Configuration.json` lub, gdy go nie ma, ze starszego `sizes.ors`. Rozpoznaje złącza `D_LED` i `ARGB_V2`, także ze wspólną nazwą. Wymaga zgodności producenta, typu, modelu, ścieżki HID i numeru złącza. Pomija zdublowane wpisy, pliki większe niż 1 MiB i liczby wykraczające poza zakres kontrolera. Odtwarza wyłącznie rozmiar pustego złącza w prywatnej sesji, bez zapisu do oryginalnego profilu. Bez danych o długości nie zgaduje liczby diod. Nieskonfigurowane wyjście może pozostać ciemne.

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
