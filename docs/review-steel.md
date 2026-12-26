# SteelNgine — przegląd i weryfikacja

[Katalog integracji](../integrations/steel/README.md#urządzenia) obejmuje 179 nazw: 56 słuchawek, 71 myszy, 37 klawiatur, 11 podkładek, 2 mikrofony i 2 zestawy głośników. Odrębne odbiorniki, wersje przewodowe i rewizje sprzętu mogą mieć różne identyfikatory USB. Oryginalny projekt oznaczał jako sprawdzone na sprzęcie Arctis Nova Pro Wireless, Rival 5 i Apex 7 TKL. Podczas tego przeglądu nie wysyłano poleceń do urządzeń.

## Ustawienia w urządzeniach

Ustawienia myszy, klawiatur, słuchawek, podkładek, mikrofonów i głośników są na wspólnych kartach, takich samych jak w innych integracjach. Edytory (światła, ekrany OLED, makra, miks, korektor programu, mikrofon) stoją pod nimi na tej samej stronie.

- Uchwyt HID należy do silnika. Panel wysyła mu pytanie o jeden egzemplarz, wskazany identyfikatorem USB, a silnik oddaje je wątkowi, który trzyma to urządzenie. Drugi z dwóch takich samych modeli dostaje osobne, krótkie połączenie.
- Zapis następuje tylko po kliknięciu. Usunięto zegary, które po dwóch sekundach zapisywały ustawienia stacji i słuchawek. Bez zmian nic nie jest wysyłane.
- Po zapisie silnik czyta urządzenie do czterech razy i porównuje wartości. Różnica jest błędem, a nie sukcesem. Ponawiany jest tylko odczyt.
- Zapis utrwala też światła. Na ten czas silnik zastępuje klatkę animacji wybranym stałym kolorem albo oddaje światła klawiaturze, a potem przywraca animację.
- Wartości, których urządzenie nie podaje, panel oznacza. Pokazuje wtedy to, co program sam zapisał w tym egzemplarzu (`saved` w `steelngine.json`). Zmiana profilu w klawiaturze usuwa te wartości.

### Myszy

Wcześniejsza decyzja o niezapisywaniu ustawień w myszy przestała obowiązywać. Czułość, odświeżanie, przyciski i czasy bezczynności trafiają do pamięci myszy poleceniem zapisu właściwym dla każdego z 76 wariantów. Program wysyła tylko zmienione części i jedno polecenie zapisu.

- Zapis wywołuje wyłącznie przycisk. Podłączenie, gra i efekt świetlny zmieniają najwyżej pamięć ulotną.
- Uśpiona mysz bezprzewodowa gubi polecenia, więc przed zapisem musi odpowiedzieć na pytanie o baterię.
- Czułość na czas gry działa po pierwszym zapisie czułości z panelu, bo dopiero wtedy wiadomo, do czego wrócić.
- Profil ze starszego pliku jest wysyłany po podłączeniu tak jak dawniej, do pierwszego zapisu z panelu. Pierwszy zapis przenosi do myszy cały ten profil.
- Rival 5 (`183C`, `183E`) może sama zapisywać kolory, dlatego dostaje najwyżej 10 klatek na sekundę.
- Polecenia `91` i `D1` przywracają ustawienia fabryczne i od razu je zapisują. Test pilnuje, że żadna mysz ich nie dostanie.

### Co zostaje w urządzeniu

| Urządzenia | Zapis |
|---|---|
| 76 wariantów myszy, Rival 50 MSI, The Sims 4, Aerox 3 Wireless Gen 2 przez kabel | w myszy |
| Apex 5 i 7 (`161C`, `1650`, `1612`, `1652`, `1618`) | `09 <profil>` w czynnym profilu; nieznany numer profilu wstrzymuje zapis |
| Apex Pro, Pro TKL, Pro Gen 3 (`1610`, `1614`, `1640`) | jak wyżej, ale tylko przy wersji 4.16, dla której opisano polecenia |
| Apex 3, 150, 100, M400, M500, M800, 350, 300, [RAW], (2014) | `09 00` |
| Arctis i Nova z poleceniem zapisu, stacje Nova Pro, Alias, Alias Pro, Arena 7 i 9 | w słuchawkach, stacji albo urządzeniu |
| Arctis Pro Wireless (`1290`) | `90 AA`, zgodnie z poprawionym źródłem |
| QcK Prism, twarda (`1507`) | `09` |

Do odłączenia działają ustawienia: Apex Pro TKL 2023 i Gen 3, wszystkich Apex Pro Mini i bezprzewodowych TKL, Apex 3 TKL, 9, M650 i M750, materiałowych podkładek QcK, Arctis 5 i pokrewnych, Siberii, Sensei Wireless, Sensei [RAW] Optical oraz Aerox 3 Wireless Gen 2 przez odbiornik.

### Klawiatury z czujnikami Halla

- Punkt zadziałania i Rapid Trigger korzystają z tabel [steelmc](https://github.com/milescoviello/steelmc) (MIT), osobnych dla każdego modelu. Zależność nie jest liniowa, więc program niczego nie wylicza pomiędzy wartościami.
- W Apex Pro, Pro TKL i Pro Gen 3 pary Rapid Tap ustawione gdzie indziej zostają na swoich miejscach. W pozostałych modelach jest jeden włącznik, który używa par zapisanych w klawiaturze, fabrycznie A i D.

### Stacje Nova Pro

Redukcję hałasu przełącza `06 BD <0–2>`, a odczytuje `06 B0`. Źródło opisuje to dla `12E0` i tylko ten model ma to ustawienie. Wymaga włączonych słuchawek. Stacja może nie pamiętać trybu po wyłączeniu i panel to zaznacza.

### Ekrany OLED

Apex Pro TKL 2023 (`1628`) i Gen 3 (`1642`) przyjmują obraz tym samym poleceniem, ale w innej kolejności bitów. Pierwsza dostaje wiersze, zgodnie z próbą OpenMouse na prawdziwej klawiaturze, druga strony po osiem punktów według [ggez](https://github.com/sourcekris/ggez). `1F 82` oddaje ekran klawiaturze. Sami nie sprawdziliśmy żadnego z tych wariantów.

## Nowe modele

- **Klawiatury:** Apex 5 i 7 z 2024 roku, Apex Pro Mini, Mini Gen 3 i Mini Wireless, Apex 150, 100, 300, [RAW], M400, M500, M650, M750 TKL, M800 i ich odmiany, OMEN Keyboard.
- **Myszy:** Aerox 3 Wireless Gen 2 (odświeżanie i bateria), Sensei Wireless (wysokość odrywania), Rival 50 MSI, The Sims 4, Sensei [RAW] Optical (odświeżanie).
- **Słuchawki:** Arctis 5 PUBG i Dota 2, Arctis Pro, Siberia 150, v2 Frost Blue, v3 Prism i [RAW] Prism, Diablo III, The Sims 4, Dell Performance AE2.
- **Inne:** mikrofony Alias i Alias Pro, głośniki Arena 7 i 9, podkładki QcK Prism i Prism Cloth Dota 2.

Światła Siberii 350 nigdy się nie włączały, bo silnik szukał ich w niewłaściwej kolekcji HID. Model podaje teraz właściwą.

## Czego nie dodano

- **Zapis w Apex Pro TKL 2023 i Gen 3.** Wymaga skasowania i zapisania całego obrazu ustawień. Przerwany zapis mógłby uszkodzić profil, a nie mamy sprzętu do próby.
- **Zasilanie 48 V w Alias Pro.** Włączone omyłkowo może uszkodzić mikrofon, a wspólny panel nie pyta o potwierdzenie pojedynczego ustawienia.
- **99 kontrolerów SteelSeries w laptopach MSI.** Mają najsłabsze źródła.
- **Osobne wpisy dla słuchawek podłączonych kablem.** Ustawienia trzyma nadajnik, więc te same słuchawki byłyby na liście dwa razy.
- **Czułość Aerox 3 Wireless Gen 2 i zapis przez jej odbiornik.** Źródło nie podaje polecenia albo nie rozstrzyga, które jest właściwe.
- **Makra i zmiana klawiszy w pamięci klawiatur.** Zostają makra programu.
- **Światła bezprzewodowych Apex Pro TKL na kablu (`1632`, `1646`).** Źródła podają `61` i `21`. Pozostał dotychczasowy kod `61`.

## Poprawki

- **Mikrofon i wyciszenie.** Przy zmianie wejścia lub zamykaniu silnika program mógł odciszyć urządzenie wcześniej wyciszone przez użytkownika. Odciszenie wymaga teraz potwierdzenia, że przed zmianą mikrofon był otwarty. Błąd odczytu stanu zachowuje wyciszenie. Ikona rozróżnia blokadę sprzętową, wyciszenie w aplikacji i oczekiwanie na przycisk rozmowy.
- **Odczyty HID.** Ucięty raport mógł połączyć nowe bajty z końcówką poprzedniej odpowiedzi. Dekodery sprawdzają faktyczną długość i wymagane pola. Stacje przewodowe pomijają bezprzewodowy stan połączenia. Ikona pokazuje poziomy baterii słuchawek i myszy z raportów oraz ładowanie. Brak baterii w słuchawkach przewodowych nie oznacza rozłączenia.
- **Wybór urządzenia.** Zgodny numer interfejsu nie wystarcza już do wysłania komendy producenta na standardową kolekcję klawiszy multimedialnych. Pętle odczytu zaległych raportów kończą się po najwyżej 32 próbach, żeby ciągły ruch urządzenia nie blokował poleceń.
- **Powrót słuchawek.** Silnik prosił stację lub odbiornik o oddanie pokrętła ChatMix tylko raz, przy starcie. Teraz prosi też po powrocie słuchawek do zasięgu i po uśpieniu komputera, pół sekundy po ostatnim połączeniu, więc seria krótkich rozłączeń daje jedno polecenie. Odłączone wyjście silnik poznaje po błędzie miernika i otwiera je od nowa, zamiast czytać błąd jako ciszę. Słuchawki lub mikrofon w innym porcie USB dostają w Windows nowy identyfikator. Wybór przechodzi na niego sam, gdy stary wpis zniknął i pasuje dokładnie jedno urządzenie. **Odśwież urządzenia** w mikserze robi to samo na żądanie. Ponowną prośbę o pokrętło sprawdzają testy bez sprzętu. Zachowania stacji po wyłączeniu słuchawek nie opisuje żadne znane źródło.
- **Praca w tle.** Odłączone urządzenia przestały podtrzymywać animacje RGB i odczyty klawiatury na ich potrzeby. Renderowanie OLED uwzględnia obecność i możliwości modelu. Analiza widma czeka, gdy nikt jej nie potrzebuje. Zmiany ograniczają zbędną pracę bez ustalania z góry oszczędności CPU.
- **Zamykanie i ustawienia.** `steelngine-engine.exe --quit` wysyła żądanie przez IPC i czeka do 10 sekund na zamknięcie połączenia. Brak aktywnego silnika jest poprawnym wynikiem. Błąd zasobnika i awaria wątku silnika kończą działanie drugiej strony. Plik `steelngine.json` usuwa konflikt z LifeNgine. Starsza konfiguracja musi zawierać obiekty `channels` i `mic`.

## Efekty systemowe

Usunięto możliwość wyłączenia ochrony AudioDG z panelu i polecenia silnika. Przy usuwaniu ostatniego efektu pozostała obsługa sprzątania wpisu ustawionego przez starszą wersję. Uruchamiany z uprawnieniami administratora silnik wyszukuje narzędzie `net.exe` przez [GetSystemDirectoryW](https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getsystemdirectoryw). Panel kieruje po VB-CABLE na stronę producenta i nie uruchamia instalatora znalezionego obok programu.

Wcześniej inne konta mogły modyfikować współdzielone dane efektu. Uprawnienia do `efekt.bin` i pamięci głosu są teraz powiązane z [SID konta instalacji](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-gettokeninformation), administratorami i [kontami systemowymi](https://learn.microsoft.com/en-us/windows/win32/secauthz/well-known-sids). Efekt odrzuca [wcześniej utworzoną pamięć o tej samej nazwie](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-createfilemappingw).

Efekt audio nadal działa dla całego urządzenia Windows. W starszej instalacji trzeba wyłączyć i ponownie włączyć efekty, aby wymienić systemową kopię DLL i odświeżyć uprawnienia. Podanie danych innego administratora w oknie UAC przypisuje uprawnienia temu kontu. Instalacja, wycofanie zmian oraz praca na komputerze z kilkoma kontami wymagają osobnej próby w Windows.

## Porównanie ze źródłami publicznymi

| Rodzina | Porównanie |
|---|---|
| Arctis Nova Pro Wireless | Zgłoszenia [HeadsetControl nr 221](https://github.com/Sapd/HeadsetControl/issues/221) i [nr 375](https://github.com/Sapd/HeadsetControl/issues/375) dokumentują warianty `1038:12E0`, `1038:12E5` i kolekcje HID interfejsu 4. |
| Rival 5 | [Historia rivalcfg](https://github.com/flozz/rivalcfg/releases) zawiera `1038:183C` i Destiny Edition `1038:183E`. [Zgłoszenie nr 165](https://github.com/flozz/rivalcfg/issues/165) dokumentuje polecenia myszy. Testy porównują pakiety z zapisanymi wzorcami dla 76 wariantów. |
| Apex 7 TKL | Identyfikator `1038:1618` można porównać z [wykazem USB](https://discussion.fedoraproject.org/t/wifi-driver-issue/78775) i [opisem klawiatury](https://hex-dump.github.io/perihub/devices/steelseries-apex-7-tkl.html). |
| Klawiatury, starsze myszy, Alias, Arena | [steelmc](https://github.com/milescoviello/steelmc) (MIT), a dla klawiatur także [OpenMouse](https://github.com/OpenMouse-Project/keyboard-protocol/blob/main/docs/steelseries-support.md) i [ggez](https://github.com/sourcekris/ggez). |
| Redukcja hałasu Nova Pro Wireless | [nova-anc](https://github.com/sromer1992/nova-anc/blob/main/docs/technical.md) |
| QcK Prism Cloth XL | Identyfikator `1038:150D` występuje w [zgłoszeniu SignalRGB](https://forum.signalrgb.com/t/wrong-mousepad-size/973) i [regułach OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/d6e9ee39780e5f3cc60a47156404fd6d48b071aa/60-openrgb.rules). |

## Zakres prób

Żadnego nowego polecenia ani zapisu nie sprawdzono na sprzęcie. Testy porównują bajty ze źródłami na atrapach urządzeń.

Regresje obejmują krótkie raporty, wybór kolekcji HID, podłączenie przewodowe, wyciszenie, nieaktywne ekrany i RGB, dane zasobnika, migrację konfiguracji, składnię SID i wybór katalogu systemowego. Zgodność identyfikatora lub wzorca pakietu nie potwierdza działania na każdym firmware.

Na sprzęcie warto sprawdzić zmianę USB na odbiornik radiowy, odłączenie podczas animacji, wznowienie po uśpieniu, zamknięcie podczas rozmowy i zachowanie wyciszenia po zmianie wejścia. Obciążenie porównywać przy zamkniętym panelu w trzech przypadkach — bez urządzeń, przy stałym świetle oraz przy aktywnym widmie i OLED.

## Kilka myszy

- Silnik wybiera kolekcję HID oddzielnie dla każdego fizycznego USB. Dwie myszy o takim samym PID dostają dwa połączenia i niezależne kolejki. Odłączenie unieważnia numer sesji, również dla oczekujących zmian DPI i kolorów.
- Podłączenie, wybór profilu gry i zmiana efektu nie wymuszają trwałego zapisu w myszy. Robi to tylko przycisk zapisu. Starszy profil bez ustalonej tożsamości wymaga sprawdzenia przypisania.
- Sterownik podświetlenia rozróżnia strefy po obu stronach Rival 5. Zatrzymanie animacji przy lokalnym trybie sprzętowym może pozostawić ostatnią klatkę. Przywracanie fabrycznego wzoru wymaga obsługi odpowiedniego polecenia przez firmware.

## Karty urządzeń w hubie

- Klawiatura i mysz prowadzą do makr i profili gier. Miks, korektor i mikrofon są na wspólnej stronie Audio. Przełącznik Audio nadal decyduje, czy moduł ma działać. Instalację osobnych korektorów można wywołać z edytowanego kanału.
- W obsługiwanych modelach karta OLED otwiera ekran wybranej klawiatury lub stacji. W samodzielnym panelu nadal można zmienić ekran w edytorze.
- Lista wsparcia numeruje identyczne myszy według klucza egzemplarza i pokazuje obie rodziny słuchawek. Dane sterownika i światła tych samych słuchawek są jednym wpisem.

## QcK i oświetlenie słuchawek

Podkładka i słuchawki korzystają z oddzielnych połączeń oraz ustawień. Przy wczytywaniu starszego profilu pierwszy wykryty model inicjuje rozdzielenie zapisanych kolorów. Wspólne RGB i wygaszanie po bezczynności sterują podkładką. Słuchawki dostają tylko ustawienia statyczne zgodne z numerem modelu, po 800 ms bez zmian. Powrót do efektu urządzenia anuluje oczekujący zapis.

Próba sprzętowa pozostaje do wykonania. Należy podłączyć QcK i słuchawki RGB w obu kolejnościach, uruchomić falę na QcK i sprawdzić, czy zmiana koloru słuchawek pozostawia falę aktywną. Silnik nadal obsługuje jednocześnie jedną podkładkę i jeden model słuchawek RGB. Oddzielne połączenia dla identycznych egzemplarzy są dostępne dla myszy.
