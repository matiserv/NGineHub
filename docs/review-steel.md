# SteelNgine — przegląd i weryfikacja

[Katalog integracji](../integrations/steel/README.md#urządzenia) obejmuje 137 nazw, w tym 46 słuchawek, 65 myszy, 17 klawiatur i 9 podkładek. Odrębne odbiorniki, wersje przewodowe i rewizje sprzętu mogą mieć różne identyfikatory USB. Oryginalny projekt oznaczał jako sprawdzone na sprzęcie Arctis Nova Pro Wireless, Rival 5 i Apex 7 TKL. Podczas tego przeglądu nie wysyłano poleceń do urządzeń.

## Poprawki

- **Mikrofon i wyciszenie.** Przy zmianie wejścia lub zamykaniu silnika program mógł odciszyć urządzenie wcześniej wyciszone przez użytkownika. Odciszenie wymaga teraz potwierdzenia, że przed zmianą mikrofon był otwarty. Błąd odczytu stanu zachowuje wyciszenie. Ikona rozróżnia blokadę sprzętową, wyciszenie w aplikacji i oczekiwanie na przycisk rozmowy.
- **Odczyty HID.** Ucięty raport mógł połączyć nowe bajty z końcówką poprzedniej odpowiedzi. Dekodery sprawdzają faktyczną długość i wymagane pola. Stacje przewodowe pomijają bezprzewodowy stan połączenia. Ikona pokazuje poziomy baterii słuchawek i myszy z raportów oraz ładowanie. Brak baterii w słuchawkach przewodowych nie oznacza rozłączenia.
- **Wybór urządzenia.** Zgodny numer interfejsu nie wystarcza już do wysłania komendy producenta na standardową kolekcję klawiszy multimedialnych. Pętle odczytu zaległych raportów kończą się po najwyżej 32 próbach, żeby ciągły ruch urządzenia nie blokował poleceń.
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
| QcK Prism Cloth XL | Identyfikator `1038:150D` występuje w [zgłoszeniu SignalRGB](https://forum.signalrgb.com/t/wrong-mousepad-size/973) i [regułach OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/d6e9ee39780e5f3cc60a47156404fd6d48b071aa/60-openrgb.rules). |

## Zakres prób

Regresje obejmują krótkie raporty, wybór kolekcji HID, podłączenie przewodowe, wyciszenie, nieaktywne ekrany i RGB, dane zasobnika, migrację konfiguracji, składnię SID i wybór katalogu systemowego. Zgodność identyfikatora lub wzorca pakietu nie potwierdza działania na każdym firmware.

Na sprzęcie warto sprawdzić zmianę USB na odbiornik radiowy, odłączenie podczas animacji, wznowienie po uśpieniu, zamknięcie podczas rozmowy i zachowanie wyciszenia po zmianie wejścia. Obciążenie porównywać przy zamkniętym panelu w trzech przypadkach — bez urządzeń, przy stałym świetle oraz przy aktywnym widmie i OLED.

## Kilka myszy

- Silnik wybiera kolekcję HID oddzielnie dla każdego fizycznego USB. Dwie myszy o takim samym PID dostają dwa połączenia i niezależne kolejki. Odłączenie unieważnia numer sesji, również dla oczekujących zmian DPI i kolorów.
- Ustawienia myszy są zapisywane lokalnie. Podłączenie, wybór profilu i zmiana efektu nie wymuszają trwałego zapisu w myszy. Starszy profil bez ustalonej tożsamości wymaga sprawdzenia przypisania.
- Sterownik podświetlenia rozróżnia strefy po obu stronach Rival 5. Zatrzymanie animacji przy lokalnym trybie sprzętowym może pozostawić ostatnią klatkę. Przywracanie fabrycznego wzoru wymaga obsługi odpowiedniego polecenia przez firmware.

## Karty urządzeń w hubie

- Klawiatura i mysz prowadzą do makr i profili gier. Na karcie słuchawek są też miks, korektor i mikrofon. Przełącznik Audio nadal decyduje, czy moduł ma działać. Instalację osobnych korektorów można wywołać z edytowanego kanału.
- W obsługiwanych modelach karta OLED otwiera ekran wybranej klawiatury lub stacji. W samodzielnym panelu nadal można zmienić ekran w edytorze.
- Lista wsparcia numeruje identyczne myszy według klucza egzemplarza i pokazuje obie rodziny słuchawek. Dane sterownika i światła tych samych słuchawek są jednym wpisem.

## QcK i oświetlenie słuchawek

Podkładka i słuchawki korzystają z oddzielnych połączeń oraz ustawień. Przy wczytywaniu starszego profilu pierwszy wykryty model inicjuje rozdzielenie zapisanych kolorów. Wspólne RGB i wygaszanie po bezczynności sterują podkładką. Słuchawki dostają tylko ustawienia statyczne zgodne z numerem modelu, po 800 ms bez zmian. Powrót do efektu urządzenia anuluje oczekujący zapis.

Próba sprzętowa pozostaje do wykonania. Należy podłączyć QcK i słuchawki RGB w obu kolejnościach, uruchomić falę na QcK i sprawdzić, czy zmiana koloru słuchawek pozostawia falę aktywną. Silnik nadal obsługuje jednocześnie jedną podkładkę i jeden model słuchawek RGB. Oddzielne połączenia dla identycznych egzemplarzy są dostępne dla myszy.
