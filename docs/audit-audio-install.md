# Przegląd poprawek 0.4.3

Punktem odniesienia jest audyt wersji 0.4.2 z rewizji `2061fd9`. Wykaz obejmuje 155 identyfikatorów, w tym 6 P1, 65 P2 i 84 P3. Jeden identyfikator może obejmować kilka objawów. Powiązane wpisy odsyłają do tej samej zmiany.

- [Sterowniki DRA, DRB, DRC](audit-hardware.md)
- [Prywatność, odczyty i podświetlenie PRB, RGX](audit-rgb-probe.md)
- [Ekrany i interfejsy SCR, SDK](audit-screen-sdk.md)
- Poniżej opisano dźwięk, instalację, katalog i testy AUD, INS, GEN.

W tabelach opisujemy zachowanie kodu, sposób sprawdzenia i granice weryfikacji. Nie przeprowadzano testów na fizycznych peryferiach, nie odinstalowywano programu ani nie instalowano efektu audio. Wymagające tego scenariusze pozostają do potwierdzenia.

| Zakres źródłowy | P1 | P2 | P3 | Razem |
| --- | ---: | ---: | ---: | ---: |
| AUD | 3 | 7 | 8 | 18 |
| INS | 1 | 3 | 13 | 17 |
| GEN | 0 | 0 | 2 | 2 |
| DRA, DRB, DRC | 0 | 24 | 24 | 48 |
| PRB, RGX | 2 | 12 | 15 | 29 |
| SCR, SDK | 0 | 19 | 22 | 41 |
| Łącznie | 6 | 65 | 84 | 155 |

Odsyłacze DRA-06, RGX-06, RGX-08 i SCR-08 nie zwiększają liczby ustaleń. Nieciągła numeracja pochodzi z audytu. Najważniejsze ograniczenia dotyczą weryfikacji pochodzenia całej instalacji (INS-06), utraty ostatnich kroków przy zaniku zasilania (AUD-14), dostępności sprzętu podczas odzyskiwania oraz zapisu cofnięcia uprawnień przy błędzie dysku (SDK-18).

## AudioNGine

Szczegóły odzyskiwania i procedura po aktualizacji są w [instrukcji miksera](audio-restore.md). Testy `sessions` i `sessions::ledger` używają odrębnych identyfikatorów sesji, zdarzeń COM i rzeczywistych plików tymczasowych.

| ID | Zmiana | Weryfikacja lub granica |
| --- | --- | --- |
| AUD-01 | Nowa instancja może odziedziczyć bazę od tej samej sesji na tym samym wyjściu, gdy pasuje głośność i wszystkie znalezione bazy są zgodne. | Osobne wpisy instancji, także przy braku potrzeby zapisu do Windows. Sprzeczne bazy wykluczają dziedziczenie. |
| AUD-02 | Ruch suwaka Windows wyznacza bazę ze zmienionego poziomu i ostatniego zastosowanego wzmocnienia. Przerwanie zapisu cofa planowaną wartość. | Przykład w teście z 40% na 41% przy połowie głośności daje bazę 82%. Przy wzmocnieniu poniżej 0,001 ruch ustala bazę bez dzielenia. Ostatnie wywołanie systemowe nie ma atomowej operacji porównania i zapisu. |
| AUD-03 | Silnik próbuje wyciszyć mikrofon również po błędzie pliku. Osobno przechowuje potwierdzenie bieżącego wyciszenia i prawo do cofnięcia zmiany. | Symulowane błędy zapisu i odczytu, ręczne odciszenie i powrót urządzenia. Po utracie potwierdzenia interfejs sygnalizuje błąd. |
| AUD-04 | Ograniczone ponowienia podmiany pliku w Windows. Przy dalszym błędzie mikser wstrzymuje nowe tłumienie i ponawia zapis w następnym obiegu. | Blokada współdzielenia na tymczasowym pliku Windows. |
| AUD-05 | Nowa baza wymusza trwały zapis. Podczas płynnego przejścia kroki trafiają do dziennika przyrostowego z numerem generacji. | Testy liczby zapisów, odtwarzania i niepełnego ostatniego kroku. Po ustabilizowaniu lub 512 rekordach powstaje nowy pełny zapis. |
| AUD-06 | Porównanie dopuszcza jedną jednostkę ostatniego miejsca liczby zmiennoprzecinkowej. | Cisza pozostaje odróżnialna od najmniejszej wartości dodatniej. |
| AUD-07 | Błędy odczytu jednej sesji pomijają ją w miksie i zestawieniu. Niepełny skan nie usuwa brakujących sesji z rejestru. | Skutki błędu całego menedżera urządzenia pozostają ograniczone do tego wyjścia. Ręczne odtwarzanie starej sesji wymaga pełnej identyfikacji. |
| AUD-11 | Po awarii silnik rezygnuje z automatycznego odciszenia i prosi o sprawdzenie mikrofonu. | Sprawdzono odzyskiwanie bez zmiany cudzej decyzji. Dwóch kolejnych zmian w czasie wyłączenia silnika nie można zaobserwować. |
| AUD-12 | Widok miksu wskazuje zaległe sesje według wyjścia. Wpisy wygasają po 30 dniach nieobecności. | Stare wpisy bez daty dostają pełny okres. Po wygaśnięciu trzeba sprawdzić głośność ręcznie. |
| AUD-13 | Zmiana wejścia lub ponowne wykrycie tego samego wyjścia zachowuje działający mikser i jego bazę. | Sprawdzono rozgałęzienie w `graph.rs`. Pozostaje odsłuch na fizycznym wyjściu. |
| AUD-14 | Trwałe punkty zapisu używają podmiany z `MOVEFILE_WRITE_THROUGH`. | Nagła utrata zasilania nadal może utracić ostatnie buforowane kroki przejścia. Nie przeprowadzano próby zaniku zasilania. |
| AUD-15 | Po panice wątku przy rozwijaniu stosu następuje zwolnienie blokady i próba odzyskania sesji. | Przy zakończeniu całego procesu działa pomocnik odzyskiwania lub następne uruchomienie. |
| AUD-16 | Po awarii start czeka na zwolnienie blokady właściciela przez ograniczony czas. | Testy zwolnienia blokady i przekroczenia terminu. Drugi działający silnik ma pierwszeństwo. |
| AUD-17 | Nieprawidłowy balans HyperX jest odrzucany. | Sprawdzono wartości na granicy i poza zakresem. |
| AUD-18 | Jedna spóźniona odpowiedź nie oddaje klawiszy głośności Windows. | Powrót następuje po serii trzech błędów. |
| AUD-19 | Skan wejść jest aktywny podczas wyboru lub używania skonfigurowanego źródła. | W spoczynku pozostaje okresowe sprawdzenie ustawień. |
| AUD-20 | Panel wysyła osobną zmianę balansu. Pełny profil nie nadpisuje nowszej pozycji pokrętła. | Obsługa polecenia w silniku i informacji zwrotnej w panelu. |
| AUD-22 | Odświeżenie czyści ostrzeżenie o odczycie, błąd nasłuchu jest logowany i ponawiany, stare pliki tymczasowe są sprzątane pod blokadą. | Dodatkowo zmieniono kolejność odinstalowania z INS-04 i opis zachowywania plików w instrukcji. |

## Instalacja i zgodność

| ID | Zmiana | Weryfikacja lub granica |
| --- | --- | --- |
| INS-01 | Po aktualizacji starego profilu bez listy gier pojawia się informacja o przypisaniu. Wygasza ją świadome zamknięcie lub dodanie gry. | Migracja konfiguracji bez przypisywania przypadkowych aplikacji do kanału. |
| INS-03 | Dla historycznych poziomów użytkownik wybiera przywrócenie lub pominięcie każdego wpisu. Przywracanie wymaga zgodnego wyjścia i jednoznacznej sesji. | Stare pliki nie zawierają ostatniej ustawionej wartości. Nie można bezpiecznie przywrócić ich automatycznie. |
| INS-04 | Kontrola odzyskiwania dźwięku następuje po zwykłym zamknięciu i przed oddaniem ustawień Logitech. | Test kolejności w `scripts/test_packaging.py`. Anulowanie zachowuje aplikację, zamknięte procesy trzeba uruchomić ponownie. |
| INS-05 | [Instrukcja](audio-restore.md) opisuje `/S _?=` i odbiór kodu 2 od właściwego procesu. | Rozwiązanie dokumentacyjne. Zwykłe `/S` nie gwarantuje propagacji kodu. Do weryfikacji w maszynie wirtualnej. |
| INS-06 | Budowanie wiąże skrót DLL z silnikiem oraz skróty silnika i DLL z panelem. Weryfikacja blokuje podmianę otwartego pliku, a kopiowanie korzysta ze sprawdzonego uchwytu. | Sprawdzono zmianę pliku oraz pakowanie niespójnego zestawu. Dotyczy też `-SkipBuild`. Częściowe zabezpieczenie. Pliki nie mają podpisu wydawcy, podmiana całego zestawu pozostaje poza granicą tej kontroli. Bez próby podniesienia uprawnień. |
| INS-07 | Deinstalator usuwa zgodny z manifestem pakiet OpenRGB i pobrane instalatory, zachowuje zmienione drzewa i dane odzyskiwania. [Instrukcja](updates.md) wymienia niezależny sterownik PawnIO. | Test na tymczasowym katalogu pobierania. Pliki zablokowane przez Windows mogą pozostać. Deinstalator zachowuje współdzielony sterownik i obce pliki. |
| INS-08 | Dziennik instalatora zapisuje stan poprzednich plików przed podmianą. Ponowne uruchomienie tej samej wersji kończy odtwarzanie przed nową próbą. | Kompilacja NSIS i test kolejności operacji. Inna wersja odmawia nadpisania transakcji. Przerwanie rzeczywistej aktualizacji pozostaje do sprawdzenia. |
| INS-09 | Publikacja pobiera opis wersji z właściwej rewizji i sprawdza jego nagłówek. | Test zgodności wersji i nagłówka not z Cargo przed publikacją. |
| INS-10 | Po wyraźnej decyzji użytkownika uszkodzony dziennik można odłożyć jako `.broken` i zacząć nowy. | Odrębne testy uszkodzonej treści i nowszej wersji. Nowszy format nie jest zastępowany. |
| INS-11 | Nari Essential Wired 051F pozostaje wyłącznie wykrywany. | Brakuje potwierdzenia sterowania tym wariantem. |
| INS-12 | Jedna nazwa zajmuje jeden punkt listy nawet przy przecinkach wewnątrz nazwy. | Test sum według producenta i kategorii. |
| INS-13 | Status Corsair wynika z trasy urządzenia. Dodano sprawdzenie tras Logitech, ASUS, Cooler Master, Genesis i Wooting poza generatorem dokumentu. | Testy identyfikacji, budowy połączeń i symulacji sprawdzają dostępność ścieżki. Zakres funkcji zależy od wersji sprzętu. |
| INS-14 | [Katalog](../checked.md) rozdziela nazwy handlowe i warianty z eksportowanymi VID/PID. | [Porównanie](v0.4.3.md) oddziela nowe nazwy, zmianę statusu i rozbudowę sterowników. |
| INS-15 | Usunięto martwe klucze z czterech wersji językowych. | `scripts/test_i18n_usage.py` sprawdza użycie w źródłach. |
| INS-16 | Pierwsza instalacja w razie kolizji nazwy wskazuje konflikt z istniejącym plikiem. | Komunikaty NSIS i sprawdzenie przed zmianą plików. |
| INS-17 | Opisano wspólne zamknięcie uruchomionych kopii w obrębie sesji Windows. | Rozwiązanie dokumentacyjne. Kopia przenośna także się zamknie. |
| INS-18 | Noty czcionek OLED są dołączane na obu platformach. | Poprawka była już w bazie `36a75a2`. Test zabezpiecza obecność sekcji w generowanych notach. |
| GEN-01 | Kontrola Clippy obejmuje całą przestrzeń roboczą Windows i wszystkie cele z `-D warnings`. | Poprawiono uwagi i dodano krok CI. Ostrzeżenia eksportu COM linkera MSVC pozostają osobne. |
| GEN-02 | Usunięto zawodną górną granicę czasu drzemek. Zwiększono czas oczekiwania testu GPU. | Dodatkowo w teście limitów usbmon przygotowano próbki przed startem odbiorcy, aby nie wysyłać do zamkniętego potoku. |

## Wyniki weryfikacji przed wydaniem

| Sprawdzenie | Wynik |
| --- | --- |
| Rust, Windows x64, cała przestrzeń robocza | 2548 zaliczonych, 0 błędów, 32 pominięte |
| Rust, Debian w WSL, skrypt `scripts/test-linux.sh` | 1483 zaliczone, 0 błędów, 19 pominiętych. Sprawdzono także reguły udev i przykładowe efekty. |
| Biblioteki Windows w PL, EN, DE i FR | W osobnym przebiegu po 2503 zaliczone i 32 pominięte dla każdego języka, przed dodaniem końcowych testów instalatora i katalogu. |
| Python | Wszystkie 90 testów w pięciu zestawach przeszło. Kontrola architektury objęła 36 pakietów. |
| Integracja SDK | Osobno uruchomiono trzy testy pomijane domyślnie. Oba przykłady dostawców i klient OLED w Pythonie przeszły próby z lokalnym serwerem. |
| Interfejs | Sprawdzono podglądy w małym i dużym oknie na odizolowanym profilu. |
| Instalacja | Skompilowano skrypt NSIS z zastępczymi plikami. Zweryfikowano powiązanie skrótów plików AudioNGine z lokalnej kompilacji deweloperskiej. |

Nie sumujemy powtarzanych zestawów. Kompilację i weryfikację ostatecznych paczek wykonuje proces wydania na GitHubie. Testy sterowników korzystają z symulacji i zapisanych danych. Pozostaje weryfikacja rzeczywistych połączeń, działania fizycznych pokręteł, odsłuchu i przebiegu instalacji oraz odzyskiwania na maszynie testowej.
