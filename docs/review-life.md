# LifeNgine • przegląd i weryfikacja

## Sprzęt

Weryfikacja obejmuje identyfikatory, opisy protokołów i symulowane odpowiedzi. Nie uruchamiano napędu kierownicy, zapisu pamięci myszy ani gier na rzeczywistym sprzęcie. Historyczne wyniki dla G29 są w [opisie źródłowej integracji](../integrations/life/README.md).

| Rodzina | Co sprawdzono | Ograniczenia |
|---|---|---|
| G25, Driving Force GT, G27, G29 | Identyfikatory C299, C29A, C29B i C24F oraz wspólny sposób ustawiania zakresu 40–900° w [hid-ids.h](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-ids.h) i [hid-lg4ff.c](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-lg4ff.c). | Pełny odczyt pozycji i przycisków jest zaimplementowany dla G29. |
| G923 PS | [Opis trybów](https://github.com/aderumier/logitech-trueforce-linux-driver/blob/master/docs/SYSFS_API.md) potwierdza C267 przed i C266 po przełączeniu. | Przełączenie przez WinUSB wymaga testu tej wersji sprzętu. G920 i G923 Xbox pozostają na osobnej ścieżce HID++. |
| LIGHTSPEED | Porównanie z [Solaar](https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/base_usb.py) i [identyfikatorami jądra Linux](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-ids.h) wykazało brak odbiornika C543. Dodano go do obsługi urządzeń za odbiornikiem. | Dziewięć znanych identyfikatorów odbiorników nie gwarantuje funkcji każdego sparowanego urządzenia. |
| Myszy, klawiatury, słuchawki | Funkcje są wykrywane w urządzeniu. [Implementacja HID++](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-logitech-hidpp.c) potwierdza sprawdzanie odpowiedzi ping i różne znaczenie statusu baterii 4 w funkcjach 1000 i 1004. | Szczegóły protokołów i wyłączeń w [katalogu](../integrations/life/URZADZENIA.md). |

## Poprawki

- **Palety RGB.** W trybach lokalnych HID++ 0x8080 i 0x8081 sprzęt otrzymuje kolory policzone według położenia klawiszy, z zachowaniem ręcznych wyjątków. Na zgodnych rewizjach 0x8070 i 0x8071 kolejność stref określa urządzenie. Stały podział i gradient są wysyłane po zmianie ustawień. Dwa kolory i gradient w efektach oddechu i cyklu korzystają z ulotnych klatek w trakcie pracy LifeNgine. Pamięć myszy nadal przechowuje tylko parametry efektów producenta. Testy korzystają z symulowanych odpowiedzi HID++.

- **Karty w hubie.** Wybór urządzenia HID++ zawęża widok do jego rodzaju i identyfikatora, także za odbiornikiem. Światła pojawiają się przy dostępnej jasności, efektach lub diodach klawiszy. Programowalne przyciski otwierają przypisania i wspólną bibliotekę makr LifeNgine. Pamięć myszy jest osobną kartą po odczytaniu profili. Wejście na kartę nie zapisuje zmian w pamięci. Zakres kierownic HID++ jest dostępny w ustawieniach urządzenia.
- **Kierownice klasyczne.** Profile gier są dostępne z panelu kierownicy. Przyciski, G-Shift i makra wymagają obsługi raportów przycisków. G25 i Driving Force GT nie pokazują karty diod. Widok samodzielny zachowuje pełny zestaw zakładek.

- **Siła zwrotna.** W próbie sprężyny i tłumienia 35% dawało żądanie 7000/10000. Parametry teraz osiągają najwyżej 3500/10000. Ograniczone są także współczynniki, bo sterownik może ignorować nasycenie zgodnie z [DICONDITION w DirectInput](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ee416601%28v%3Dvs.85%29). Próba w panelu wymaga odczytu położenia. Brak zgodności z DirectInput, kilka kierownic lub rozłączenie właściciela próby przerywa operację. To limit żądania wysyłanego przez oprogramowanie. Nie mierzono rzeczywistego momentu na wale ani drogi zatrzymania.
- **Pamięć myszy.** Błąd odczytu lub zła suma kontrolna nie oznaczają pustego sektora. Przed zapisem wykonywane są kopie wszystkich zmienianych sektorów. Po błędzie podejmowana jest próba cofnięcia również wcześniejszych zapisów. Zablokowano wyłączenie ostatniego zapisanego profilu, niepasujące tabele przycisków, błędne numery profili i uszkodzone kopie. Odłączenie lub utrata zasilania w trakcie zapisu nadal mogą uniemożliwić odzyskanie danych.
- **Konfiguracja i stan.** Osobny plik `lifengine.json` obok programu zapobiega kolizji ze SteelNgine. W tym samym katalogu można odczytać stare `ustawienia.json`, jeśli zawiera rozpoznawalne ustawienia kierownicy. Panel i zasobnik rozróżniają rzeczywisty procent, przybliżony poziom i napięcie baterii. Zmiana kolejności profili zachowuje wybór po nazwie pliku gry.
- **Praca w tle.** Uśpiono wątek telemetrii poza grą. Usunięto wątek pośredniczący dla każdego źródła przycisków oraz kopiowanie całej listy urządzeń przy każdej klatce podglądu. Klient bez podglądu nie odbiera klatek. Test telemetrii używa prywatnych nazw pamięci współdzielonej, żeby nie zmieniać danych uruchomionej gry.

## Weryfikacja po zmianach

Na Windows uruchom `cargo test -p lifengine-core -p lifengine-device -p lifengine-engine -p lifengine-ets2 -p lifengine`. Testy obejmują m.in. odmowę drugiego zapisu, cofnięcie zmian, niepełne raporty, wybór kierownicy, poziomy baterii i niezależność klientów IPC. Fizyczne potwierdzenie wymaga osobnego sprawdzenia każdej rewizji, odłączenia i ponownego podłączenia oraz porównania raportowanych stanów z urządzeniem.
