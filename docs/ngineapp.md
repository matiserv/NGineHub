# NgineApp i NGineHub

NgineApp jest osobnym projektem dla Androida 9 lub nowszego. Do prób z NGineHub służy APK w wersji debug. Paczki NGineHub dla Windows i Linuksa nie zawierają aplikacji na telefon. Serwer mobilny jest częścią NGineHub dla Windows i działa także po zminimalizowaniu okna. Wymaga działającego huba.

## Parowanie w sieci lokalnej

1. Na PC otwórz **Ustawienia → NgineApp**. Wybierz prywatny adres IPv4 karty, która łączy komputer i telefon. Włącz połączenia. Usługa nasłuchuje na wybranym adresie i porcie TCP 47326. Po zmianie adresu wyłącz i ponownie włącz usługę na odpowiedniej karcie.
2. Wybierz **Dodaj telefon**. Zaproszenie jest ważne trzy minuty. Zeskanuj QR albo wpisz adres i ośmiocyfrowy kod na telefonie. W drugim przypadku sprawdź, czy cały odcisk SHA-256 na obu ekranach jest identyczny.
3. Porównaj sześciocyfrowe kody. Sprawdź nazwę telefonu, zaznacz potrzebne uprawnienia i zaakceptuj. W dowolnym momencie możesz zmienić uprawnienia lub usunąć telefon w tej samej karcie.
4. Na telefonie otwórz kartę urządzenia i odczytaj ustawienia. Widok prosty i zaawansowany współdzielą szkic. W przypadku konfliktu porównaj go z bieżącym stanem przed ponownym zastosowaniem.

Wystarczy lokalne połączenie z komputerem. Pozostaw przekierowania routera wyłączone. Serwer mobilny nie wymaga uruchamiania starszego HTTP v1 w sieci ani udostępniania SDK. Zmiana tożsamości huba wymaga ponownego parowania. Po utracie telefonu cofnij dostęp na PC. Usunięcie danych aplikacji czyści wyłącznie lokalny dostęp na telefonie.

## Uprawnienia i zakres

| Uprawnienie nadane na PC | Dostępne czynności |
| --- | --- |
| Odczyt | Stan i baterie, odczyt obsługiwanych ustawień, dostępne sceny. Brak zaznaczonych dodatkowych uprawnień daje dostęp tylko do odczytu. |
| Bieżące sterowanie | Zmiany ulotne, aktywacja scen, podgląd RGB, audio, układy ekranów, przełącznik nakładki. |
| Profile i makra | Edycja profili i przypisań gier, sekwencje klawiszy i opóźnień, sceny. Zmiany mapy i grup Studio oraz edycja zestawu profili zawierającego DPI Shift lub osie analogowe wymagają również bieżącego sterowania. |
| Zapis sprzętowy | Zapis ustawień do urządzenia, wybór obsługiwanego profilu sprzętowego. Ręczne przesyłanie na obsługiwane ekrany wymaga również bieżącego sterowania. |
| Hub | Skanowanie, alerty, osobne przełączniki autostartu, sprawdzenie dostępności aktualizacji oraz układy nakładki globalne i dla gier. |
| Nagrania | Stan, pauza, zapis klipu, konfiguracja wcześniej zatwierdzonych gier, biblioteka, odtwarzanie z dźwiękiem, przypinanie oraz eksport przyciętej kopii z miksem. |
| Diagnostyka | Dostępne pomiary PC i zestawienie sprzętu. Listy programów w mikserze wymagają tego zakresu. |

Ograniczenie do wybranych egzemplarzy ukrywa wspólne sterowanie sprzętem, w tym Studio, ekrany i audio. Dostęp do klipów jest odrębnym uprawnieniem. Przyznawaj zapis, sterowanie, dostęp do nagrań i edycję makr tylko zaufanym telefonom. Zmiana widoku nie przyznaje uprawnień.

Wybór nowych okien i źródeł do nagrywania, lokalnych plików EXE lub CSV dla nakładki, instalacja aktualizacji i zatwierdzenia systemowe pozostają na komputerze. Telefon może otworzyć odpowiednie okno w hubie. Pliki do importu profili, makr i multimediów wybiera się w systemowym oknie Androida. Sprzęt zgłaszający wyłącznie obecność może nie udostępniać edytora. Urządzenie zajęte lub bez jednoznacznego dopasowania nie zostanie zastąpione innym egzemplarzem.

## Zarządzanie z telefonu

| Obszar | Co można zrobić | Gdzie sprawdzić wynik |
| --- | --- | --- |
| 03.1 Urządzenia | Odczytać ustawienia i ostrzeżenia, wyświetlić grafikę, podejrzeć skok klawisza, przetestować lub skalibrować kontroler. Przejrzeć historię i przywrócić zgodne ustawienia dla tego egzemplarza i banku pamięci. Hub oferuje czynności zgłoszone przez sterownik danego egzemplarza. | Karta urządzenia po odczycie, wyniki pól po zapisie. Sesja testowa kończy się po zatrzymaniu, cofnięciu zgody lub bezczynności. |
| 03.2 Profile | Kopiować, usuwać, importować i eksportować profile oraz makra. Powiązać profil z grą, edytować warstwy i kroki. Zastąpić lub wyłączyć klawisz. Zmiana przypisań globalnych wymaga dostępu do wszystkich urządzeń. | Profil obsługiwanego urządzenia. Zapis sprzętowy wymaga osobnego uprawnienia. |
| 03.3 RGB | Wyszukiwać efekty, zaznaczać ulubione, zmieniać paletę, kierunek, trasę, reakcje na grę i tło. Przesuwać sprzęt na mapie, nadawać efekt grupie, malować klawisze i strefy. Konfigurować dostępne kanały oraz długości ARGB. | Wspólne Studio, karta grupy i karta urządzenia. Gwiazdki zapisują się po zastosowaniu szkicu. |
| 03.4 Audio | Sterować ChatMix, wyjściami, przypisaniami aplikacji i ustawieniami wstępnymi. Przeciągać punkty korektora, aby zmienić częstotliwość i wzmocnienie. Hub oblicza krzywą szkicu bez zmiany dźwięku przed zatwierdzeniem. Ustawiać filtry mikrofonu, bramkę, odsłuch i odszumianie. | Karty AudioNGine oraz aktywnych urządzeń Windows. Dostępność zależy od działającego silnika i urządzeń. |
| 03.5 ScreenNGine | Zmieniać strony, warstwy, ich kolejność, widżety i media. Zobaczyć podgląd wygenerowany w hubie, przesłać układ na zgodny ekran. | Podgląd obrazu lub krótkiej animacji w edytorze. Duże klatki mogą być pomniejszone na potrzeby transmisji. |
| 03.6 momentsNgine | Zmieniać parametry bufora, reguły i czyszczenie. Wyłączyć nagrywanie dla gry albo osobno dźwięk gry, mikrofon lub Discord. Włączenie źródła wymaga zgody na PC. Przeglądać miniatury, przewijać filmy, przypinać, eksportować i usuwać klipy. | Biblioteka huba. Aby usunąć przypięty klip, najpierw go odepnij. |
| 03.7 Nakładka | Wybierać monitor, skróty, pomiary, źródła, układ globalny oraz układy dla gier. | Edytor nakładki. Wybór nowego EXE lub CSV otwiera okno na komputerze. |
| 03.8 Hub | Sterować integracjami i ich autostartem niezależnie od autostartu huba. Ponowić wykrywanie, restartować obsługiwane moduły RGB, zmieniać obsługę USB w rgbNgine, wygaszanie w SteelNGine i ustawienia dopuszczonych rozszerzeń. Tworzyć i testować alerty, sprawdzić diagnostykę, uprawnienia telefonu i aktualizacje, zarządzać kopiami ustawień. | Panel integracji lub aktualizacji w hubie. Przyznawanie uprawnień, uruchamianie poleceń rozszerzeń i instalacja pozostają na PC. |
| 03.9 Widoki | Przypinać karty i akcje, ustawiać kolejność, wrócić z trybu zaawansowanego do prostego z zachowaniem szkicu. | Pulpit telefonu zapamiętany dla danego komputera. |
| 03.10 Synchronizacja | Porównać wersję początkową, aktualną wersję PC i własny szkic. Połączyć rozłączne zmiany list, stref i sekwencji. Przy konflikcie wybrać wersję, przy częściowym zapisie sprawdzić wynik każdego pola. Po utracie odpowiedzi odczytać wynik po identyfikatorze. | Komunikat z wynikami pól i aktualny stan odczytany z huba. |

### Warstwy, gesty i czasowa zmiana DPI

W zaawansowanym widoku przypisań wybierz przycisk i przypisz **Przytrzymaj warstwę** lub **Przełącz warstwę**. Po zapisaniu możesz przypisać pozostałym przyciskom skróty na drugiej warstwie. Przycisk przełączania zostaw na niej wolny, aby dało się wrócić.

W trybie **Dodaj akcję** wybierz **Gest myszy**, kierunek, skrót i minimalny ruch. Zapis dotyczy wybranego kierunku. Pozostałe skróty zachowują swoje wartości. Przy pierwszym przypisaniu wszystkie kierunki domyślnie wysyłają klawisze strzałek. Cofnięcie myszy w pobliże początku przed puszczeniem przycisku anuluje gest.

Opcja [**DPI Shift**](dpi-shift.md) wymaga myszy z obsługą chwilowej zmiany czułości. Przytrzymanie przycisku na myszy zmienia DPI, a wykryta ręczna zmiana ma pierwszeństwo przy zwalnianiu. Akcje są wykonywane na PC przy działającym hubie. Edycja z telefonu nie symuluje naciśnięć na żądanie.

W profilu [zgodnej klawiatury](keyboard-controls.md#analogue-xbox-axes-on-windows) włącz **Analogowe osie Xbox**. Wybierz klawisze dla obu drążków i spustów oraz ustaw początek ruchu i pełne wychylenie. Dany klawisz można przypisać tylko raz. Zapis mapowania zachowuje dotychczasowy stan włączenia profili. Podgląd nacisku i wyjście XInput działają na komputerze. Sterowanie w grze wymaga osobnego sterownika kontrolera w Windows.

### Kopie i konflikty

Hub przechowuje na PC po jednej kopii dla alertów, nakładki, autostartu, aktywności integracji, scen, ustawień nagrywania oraz układu każdego ekranu. Nowa kopia w danej kategorii zastępuje poprzednią. Kopie nie obejmują nagrań ani zawartości plików multimedialnych, makr i skryptów. Przywracanie nie nadaje zgód, zachowuje bieżące limity usuwania klipów i wybór plików CSV. Jeśli zmieniła się lista gier nakładki, hub odmówi przywrócenia. Automatyzacje pobierające kolor z pulpitu konfiguruje się na PC.

Gdy PC i telefon zmienią różne strefy, można zachować obie zmiany. Przy różnych kolorach tej samej strefy wybierz kolor z PC albo z telefonu. Jeśli edycje makra nachodzą na siebie, wybierz całą sekwencję. Przejrzyj połączony szkic przed wysłaniem. Zmiana trybu widoku zachowuje zaawansowane pola.

### Wspólny podgląd RGB

Lista i dostępność wzorów wynikają z [katalogu efektów](../core/runtime/src/desk/catalogue.rs). Wspólny [renderer miniatur](../core/ui/src/lighting/reel.rs) generuje też klatki dla telefonu. NgineApp odbiera PNG i czas wyświetlania. Wybór na telefonie korzysta z tych samych identyfikatorów, źródeł i pliku ulubionych co Studio. Karta urządzenia ogranicza wybór zgodnie z możliwościami, na przykład do wzorów nieruchomych przy zapisie w pamięci. Grupa dziedziczy efekt główny po wyłączeniu własnego efektu. Obraz i skrypt są dostępne w zakresie obsługiwanym przez Studio.

Nazwy efektów i parametrów pochodzą z aktywnego języka huba. Przy wyborze skryptu aplikacja odczytuje z PC wartości początkowe, zakresy i przełączniki. Na mapie przeciągnij pędzel po strefach. Gumka przywraca w danym miejscu animację efektu. Hub wysyła klatki z kolorami dla rzeczywistego układu klawiszy lub stref.

Podgląd szkicu używa sygnałów demonstracyjnych. Nie otwiera mikrofonu, nie odczytuje klawiatury i nie przesyła pulpitu. Wybór pliku RGB obsługuje PNG, JPEG, BMP lub GIF do 32 MiB zgodnie z dekoderem Studio. Własny skrypt instaluje się na PC. Osobna akcja podglądu na sprzęcie stosuje efekt na maksymalnie 10 sekund. Hub kończy podgląd wcześniej po cofnięciu zgody lub utracie kontaktu z telefonem. Jeżeli grze przyznano tymczasowe sterowanie RGB, wybór sceny zapisuje ją do przywrócenia po zwolnieniu sterowania. Zmiana ręczna na PC ma pierwszeństwo.

## Kontrakt mobilny v1

Serwer jest domyślnie wyłączony. [Warstwa mobilna](../core/runtime/src/mobile.rs) korzysta z TLS i własnego certyfikatu tej instalacji. Klient zapamiętuje odcisk, a dane dostępowe chroni kluczem Android Keystore. Po stronie PC tożsamość usługi i rejestr telefonów chroni Windows DPAPI. Serwer nie instaluje certyfikatu w systemowym magazynie zaufania.

| Metoda i ścieżka względem `/mobile/v1/` | Działanie |
| --- | --- |
| `POST pair` | Nazwa telefonu i jednorazowe zaproszenie. Zwraca bilet oraz kod porównawczy. |
| `POST claim` | Telefon z biletem odbiera dostęp po potwierdzeniu przez użytkownika na PC. |
| `GET state` | Pełny stan z wersją protokołu, numerem rewizji, kartami i dozwolonymi akcjami. Klient odświeża go na pierwszym planie. |
| `GET state/{revision}` | Przy zgodnej podstawie zwraca `base`, `order` i zmienione karty w `items`. Brak identyfikatora w `order` oznacza usunięcie. Po utracie podstawy lub zmianie uprawnień serwer zwraca pełny stan. |
| `POST render` | Karta, wersja, rodzaj podglądu i szkic. Animacje zwracają `frames` (PNG w Base64) i `ms`. Podgląd mapy `paintN` przesyła jeden piksel na strefę, a korektor `eq` zwraca próbki krzywej i uchwyty pasm. Podgląd nie wykonuje operacji zapisu. |
| `POST upload` | Tymczasowy plik telefonu, identyfikator UUID, rozszerzenie z listy obsługiwanych formatów, offset w bajtach, dane Base64, flaga końca. Limit wynosi 384 KiB danych na część i 64 MiB łącznie. Operacja importu odbiera plik raz przez pole `__file`. |
| `POST action` | Zawiera `id` żądania, `target`, `version`, `action` i zmienione pola `changes`. |
| `GET result/{id}` | Sprawdza wynik własnej operacji po zerwaniu połączenia. Historia jest ograniczona do 256 operacji na telefon i 15 minut działania procesu. |
| `GET media/{id}` | Zwraca MP4 z indeksu biblioteki. Obsługuje zakres bajtów. Wymaga uprawnienia do klipów. |

Bilet i stały token trafiają w nagłówku `Authorization: Bearer`. Adresy zasobów wykorzystują identyfikatory huba. Klient nie przesyła surowych poleceń HID ani dowolnych ścieżek PC. [Model pól](../core/runtime/src/mobile/model.rs) określa zakresy, jednostki, dostępne opcje, tryb widoku i możliwość zapisu. [Obsługa poleceń](../core/ui/src/mobile.rs) sprawdza uprawnienia, bieżącą wersję i stan sprzętu.

Stan `verified` oznacza potwierdzenie przez urządzenie. `saved` oznacza zapis w hubie. `applied` dotyczy bieżącej zmiany lub przyjęcia polecenia przez działający moduł. Przy `partial` rozwiń wyniki pól. Przy `unconfirmed` sprawdź stan urządzenia. `conflict` oznacza zmianę podstawy edycji. Nie powtarzaj zapisu sprzętowego automatycznie po błędzie.

## Sprawdzenie

W NGineHub uruchom `cargo test --locked -p ngine-core -p ngine-ui --lib -- mobile:: mobile_media_only scenes:: preferences::channels::remote:: audio_tools::remote:: lighting::reel::`. Osobne repozytorium NgineApp opisuje w `BUILD.md` kompilację, podpisywanie i test połączenia z izolowanym serwerem Rust. Wersja QA używa danych przykładowych, wersja debug łączy się z rzeczywistym hubem.

Na Windows można powtórzyć test klienta debug i serwera Rust. Użyj świeżego emulatora bez powiązania, ustaw `ANDROID_HOME` i zastąp przykładowy numer wynikiem z `adb devices`. Uruchom w katalogu NGineHub przy projektach w sąsiednich katalogach.

```powershell
..\NgineApp\gradlew.bat -p ..\NgineApp :app:assembleDebug :app:assembleDebugAndroidTest
python -B scripts/check_ngineapp_emulator.py --serial emulator-5554
```

[Skrypt](../scripts/check_ngineapp_emulator.py) instaluje wariant debug i jego testy. Łączy je przez `adb reverse` z dwoma kolejno uruchamianymi serwerami na 127.0.0.1. Pierwszy test obejmuje parowanie, TLS, magazyn kluczy, zmiany stanu, przesyłanie plików i odczyt fragmentów wideo. Drugi korzysta z [izolowanego środowiska](../core/ui/src/mobile/emulator.rs) z dwiema symulowanymi myszami, mikserem i ekranem. Klient zapisuje profil gry, makro, kolory, ChatMix, EQ i układ OLED. Przerywa połączenie po przyjęciu zapisu i odczytuje potwierdzenie po identyfikatorze. Następnie skrypt restartuje usługę i ponownie instaluje APK z zachowaniem danych. Oddzielny klient tylko do odczytu obserwuje zmianę sceny i zachowuje dostęp po odwołaniu pierwszego klienta.

Serwery korzystają z jednorazowych danych testowych. Przekierowanie i tymczasowy profil są usuwane po próbie. APK pozostają w emulatorze. Test nie uruchamia silników sprzętowych, nie skanuje aparatem i nie sprawdza realnego Wi-Fi ani restartu Windows.
