# Weryfikacja odczytów, prywatności i podświetlenia

Zakres dotyczy wersji 0.4.3. Weryfikacja obejmuje kod, syntetyczne raporty HID, atrapy urządzeń, pliki tymczasowe i testy między procesami. Nie łączono się ze sprzętem użytkownika. Nie potwierdzono fizycznie reakcji urządzeń, dostępności po zmianie aktywnego okna ani trwałości ustawień w pamięci sprzętu.

## Odczyty i raporty

| ID | Zmiana | Sprawdzenie lub ograniczenie |
|---|---|---|
| PRB-01, RGX-04 | Bariera rozpoznaje `lamp-array/<USB>` i sufiksy odbiornika. Wykrywanie oraz otwarcie, sprawdzenie, zapis i oddanie LampArray uwzględniają nagrywanie. Niepewne interfejsy nie dostają uchwytu do sterowania. | `hid::lent` i `windows_devices`. Testy nie zapisują ramek na USB. |
| PRB-02 | Dłuższy nagłówek Corsair 2B1B, 2B42, 2B43, 2B1C i 2B31 podlega osobnej regule przed Bragi. Treść pamięci pozostaje ukryta przy obu ustawieniach zgody. | Próbki obu poleceń i pięć scen sprawdzanych w gotowym raporcie. |
| PRB-03 | Obserwacja bez poziomu podtrzymuje obecność. Po rzeczywistym zniknięciu sprzęt znika ze zbioru wejściowego alertów. | Sekwencja 0%, brak poziomu, 35%, odłączenie. Historyczny poziom nie trafia do alertów. |
| PRB-04 | Skrzynka odczytów przeżywa limit ośmiu sekund. Odczyty wspólnego sterownika spływają po każdym urządzeniu. Monitor odbiera spóźnione odpowiedzi również w pięciosekundowych przerwach. | Symulacja wyniku po dziewięciu sekundach i odrzucenia wyniku z innej generacji skanu. Pomiary starsze niż 75 sekund nie są aktualne. Zewnętrzny silnik może zwracać zbiorczą migawkę. |
| PRB-05 | Pytanie o poziom XP Air omija polecenie 4E. Barracuda pomija w tle Remote i zapis 225. HECATE odczytuje stan bez otwierania sesji ustawień. | Atrapy sprawdzają wysłane polecenia. Odbiornik wymagający trybu zdalnego może nie podać poziomu w tle. Ręczne otwarcie panelu zachowuje pełny protokół. |
| PRB-06 | Lista procesów do raportu jest szersza od listy programów blokujących sesję. Usługi Synapse i RzSDKService same nie zatrzymują odczytu. | Test nazw procesów. Panel informuje o blokadzie przy aktywnym Synapse, OpenRazer lub obcym OpenRGB. Wymaga sprawdzenia na komputerze z usługami producenta. |
| PRB-07 | Systemowy klucz USB wskazuje pojedynczy rozpoznany slot. Historia pamięta właściciela, nawet jeśli w tej rundzie odpowiada tylko Windows. | Test jednej instancji i kilku slotów. Odczyt rodzica bez jednoznacznego dopasowania jest pomijany. |
| PRB-08 | Nazwy pochodzące z pakietów SDK i Windows Lighting są zastępowane kategorią w diagnostyce. Zweryfikowany rodzic USB pozwala pokazać VID i PID. | Test nazw sieciowych, pakietu i LampArray. |
| PRB-09 | Po pięciu minutach bez raportu i bez obserwacji wpis wygasa. Upływ kolejnej minuty w tekście historii nie wymusza odrysowania całej aplikacji. | Test usunięcia historycznego wpisu. Fizycznie obecne urządzenie zachowuje ostatni poziom z informacją o wieku. |
| PRB-10 | Odczyty bez klucza instancji otrzymują oddzielne klucze z numerem wystąpienia. | Test dwóch sztuk. Bez identyfikatora sprzętowego nie ma możliwości zagwarantowania kolejności po ponownym podłączeniu. |
| PRB-11 | Polityka obejmuje MSI 761, klawiatury Cooler Master, ROCCAT XP Air i audio, słuchawki Razer, Logitech G930, A50 i Centurion oraz dodatkowe rodziny AimNGine. | Osobne sceny importu i końcowego raportu. Przy niepełnym opisie danych zachowujemy numer raportu oraz długość. Test wymaga sceny dla każdej rodziny z nowej grupy reguł i sprawdza wszystkie PID zapisane w tych regułach. |
| PRB-12 | EL1 korzysta z reguł 8K. Dla pozostałych rewizji Endgame raporty A0 i A1 ukrywają przypisania. Rodzina OT ma osobną regułę. Raport 08 CompX pozostaje niezależny. | Syntetyczne raporty EL1 oraz nieznanego PID, także po wyrażeniu zgody na nierozpoznane dane. |
| PRB-13 | Odczyt Logitech korzysta z ostatniego skanu USB. Po braku odpowiedzi rośnie liczba pomijanych rund. Udany odczyt zeruje licznik. | Milczący odbiornik jest pytany w rundach 1, 3 i 7 na dziesięć. Inna sztuka nie jest wstrzymywana. |
| PRB-14, RGX-18 | Wszystkie testowe znaki, w tym `busy-any`, są oddzielone od uruchomionego huba. Proces potomny testu dziedziczy przestrzeń nazw rodzica. | Test izolacji i testy wzajemnego wykluczania w osobnych procesach. |

## Oświetlenie i zgodność zapisów

| ID | Zmiana | Sprawdzenie lub ograniczenie |
|---|---|---|
| RGX-01 | Konflikt z procesem OpenRGB daje tymczasowy `WouldBlock`. Zmiana efektu przez użytkownika zachowuje `ResourceBusy`. Witmod zgłasza tymczasową niedostępność przy konflikcie. | Test rozróżnia odmowę zmiany świateł i dozwolone wykrywanie. |
| RGX-02 | Otwieranie sesji i ręczna zmiana długości używają wspólnej listy rodzin obejmującej ASUS. | Próby dla ASUS, Gigabyte, MSI i Cooler Master. |
| RGX-03 | Panel ARGB i przestawianie składowych kolorów rozpoznają istniejące identyfikatory `argb/1` do `argb/3` modelu 0F2C. | Trzy różne kolejności barw w jednej klatce. |
| RGX-05 | Przełączniki `led/n` z wersji 0.4.1 pozostają aktywne przy mapie fizycznych portów. Podgląd uwzględnia te same wykluczenia. | Próbki ustawień dwóch urządzeń i nieistniejącej diody. Pozycje nie są przesuwane. |
| RGX-06 | Wspólny zakres z DRC-01. Przejście ze sterownika OpenRGB do MSI 761 uwzględnia wcześniej zapisany wygląd. | Powiązanie wymaga jednoznacznej płyty. Szczegóły migracji długości opisuje [rozliczenie DRC-01](audit-hardware.md). |
| RGX-07 | Dla starszego pliku z długością odczyt początkowy jest zapisywany przed pierwszym odtworzeniem. Powrót do poprzedniego wyboru również utrwala wartość. | Przebieg 0 → 60 → 80 → 60 i ponowne wczytanie. |
| RGX-08 | Wspólny zakres z DRA-10. Obsługa sparowanego odbiornika SLIPSTREAM jest rozliczana w [audycie sterownika Corsair](audit-hardware.md). | Wydajność transmisji fizycznej wymaga pomiaru na sprzęcie. |
| RGX-09 | Ustąpienie konfliktu aktualizuje licznik wznowienia i budzi malarzy. Silnik SteelSeries odtwarza raz także nieruchomą klatkę. | Test przejścia zajęty → wolny oraz test pojedynczego ponowienia statycznego koloru. |
| RGX-10 | W trakcie nagrania lub konfliktu sterownik zgłasza stan wstrzymania. Status jest tłumaczony i uwzględniony w diagnostyce. | Test wątku sterującego z zajętym urządzeniem. |
| RGX-11 | Wadliwa definicja jednego urządzenia lub portu nie usuwa poprawnych ustawień sąsiadów. Odczyt i synchronizacja pliku odbywają się poza blokadą animacji. | Test zapisu innego portu z zachowaniem nierozpoznanych wartości. Nieprawidłowa składnia całego JSON nadal uniemożliwia bezpieczny zapis tego pliku. |
| RGX-12 | Sprawdzenie procesów i gniazd wykonuje jeden odświeżający wątek poza blokadą. W czasie konfliktu monitor czeka na zwolnienie świateł. | Test pojedynczego sprawdzenia i starzenia wyniku. Pierwszy odczyt lub odczyt po dłuższej bezczynności może poczekać na system. |
| RGX-13 | Uszkodzony plik długości nie jest odtwarzany. Jawna edycja przygotowuje nowy plik, synchronizuje go i podmienia po potwierdzeniu odpowiedzi kontrolera. | Test nieprawidłowego JSON i przekroczenia rozmiaru. Błędy dostępu pozostają błędami. |
| RGX-14 | Zmiana profilu Wooting FW 1.x budzi malarza i zgłasza termin ponowienia. | Test nowej klatki i usunięcia żądania po wysłaniu. |
| RGX-15 | MSI 761 odrzuca poprawną klatkę bez uchwytu po zwolnieniu urządzenia. | Test atrapy zamkniętego kontrolera w `integrations/msi/src/native.rs`. |
| RGX-16 | Subskrypcja `AvailabilityChanged` pozostaje aktywna również po utracie kontroli. Zdarzenie zleca nowy skan. Panel opisuje wymaganie pierwszego planu. | Wydanie bez tożsamości pakietu i rozszerzenia nie deklaruje sterowania w tle. [Zasady Windows](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/lighting-dynamic-lamparray). |
| RGX-17 | Wspólny zakres z DRA-06. Zastany efekt 8 nie jest samodzielnym dowodem obecności innego procesu Razer. | Wymagana weryfikacja na urządzeniu po zakończeniu obcego programu i po awarii. |
| RGX-19 | Zewnętrzny OpenRGB wstrzymuje lokalne oświetlenie, w tym ramki HID++ Logitech. Trasy LAN pozostają niezależne. | Próba na atrapie Logitech i [zasady współdzielenia](rgb-ownership.md). Użytkownik powinien przypisać lampę sieciową tylko jednej aplikacji. |
