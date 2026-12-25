# Podświetlenie GigaNgine i GainNgnie na Windows

## Kiedy powstaje proces

Ekran integracji i odczyty sprzętu nie wymagają OpenRGB. Dopiero przycisk **Steruj podświetleniem** łączy się z serwerem użytkownika na `127.0.0.1:6742`. Hub sprawdza jego protokół. Zastanego procesu nie zamyka. W razie braku serwera wykonuje następujące czynności.

1. [package.rs](../core/runtime/src/openrgb/package.rs) sprawdza kopię w `%LOCALAPPDATA%\NGineHub\OpenRGB-1.1-x64`. Przy pierwszym użyciu lub wykryciu uszkodzenia pobiera [oficjalne wydanie portable](https://openrgb.org/releases.html) z Codeberg. ZIP ma 22 019 605 bajtów. W kodzie zapisano SHA-256 archiwum oraz kompletu rozpakowanych plików. Sumy obliczono podczas przygotowania integracji. Przed zmianą wydania trzeba zweryfikować nowy pakiet i listę detektorów. Serwer nie jest częścią instalatora NGineHub.
2. [managed.rs](../core/runtime/src/openrgb/managed.rs) uruchamia serwer bez okna, z osobnym profilem tymczasowym i losowym portem na `127.0.0.1`. Proces ma zwykłe uprawnienia użytkownika. Przy zamknięciu panelu proces kończy się. [Windows Job Object](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) ogranicza ryzyko osierocenia procesu po awarii. Protokół SDK nie uwierzytelnia innych lokalnych aplikacji.
3. [Klient SDK](../core/runtime/src/openrgb.rs) pobiera opisy, filtruje po rodzinie kontrolera i odrzuca puste konfiguracje LED. Przy wysłaniu koloru pobiera listę ponownie i sprawdza jednoznaczność wyboru. Protokół 1 nie potwierdza fizycznego stanu LED.

## Zakres detekcji

[Listę nazw](../core/runtime/src/openrgb/detectors.txt) przygotowano na podstawie rejestracji detektorów [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers). Dosłowny zapis `\x20` oznacza końcową spację w jednym z kluczy. Dla serwera uruchamianego przez hub włączamy odpowiednie detektory RGB Fusion i GPU GIGABYTE albo Palit i Gainward. Pomijamy m.in. skan starszych Palit GTX 10xx. Użytkownik może też korzystać ze swojego wcześniej skonfigurowanego serwera.

Filtr nazw ogranicza skanowanie. Nie izoluje sprzętu przed samą enumeracją magistrali i procedurami inicjalizacji OpenRGB. [Detekcja](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/DetectionManager.cpp) może aktywować brakujące w konfiguracji detektory. [Sterownik GIGABYTE USB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/GigabyteRGBFusion2USBController.cpp#L79-94) przy wykryciu może zresetować stan kontrolera. Dlatego nie uruchamiamy tej operacji w tle po zalogowaniu do Windows. Jeśli diody należą do innej aplikacji, najpierw zakończ w niej sterowanie.

## Sterownik tylko po zgodzie

[PawnIO](https://pawnio.eu/) jest opcjonalnym sterownikiem jądra Windows. Nie jest potrzebny do odczytu telemetrii NVIDIA ani do sterowania przez HID USB. Może być potrzebny do SMBus na starszej płycie. GigaNgine pokazuje opcję po nawiązaniu połączenia, jeśli nie znaleziono pasującego kontrolera. Brak wyniku może również oznaczać nieobsługiwany model.

- Zgoda dotyczy jednej próby. **Nie teraz** oraz Escape zamykają okno. Dopiero **Zgadzam się, zainstaluj** uruchamia pobranie z [oficjalnego wydania 2.2.0](https://github.com/namazso/PawnIO.Setup/releases/tag/2.2.0).
- [Moduł Windows](../core/runtime/src/openrgb/pawnio.rs) sprawdza rozmiar, SHA-256 i podpis Authenticode. Po akceptacji UAC instalator działa automatycznie. Hub sprawdza kod wyjścia i rejestrację sterownika. Nie usuwa sterownika przy odinstalowaniu aplikacji.
- Dostęp do SMBus może wymagać osobnego serwera OpenRGB uruchomionego przez administratora. [Uprawnienia urządzenia PawnIO](https://github.com/namazso/PawnIO/blob/master/PawnIO/PawnIO.inf.in) różnią się od możliwości zwykłego procesu. Hub nie podnosi uprawnień pobranej kopii portable. W takim przypadku użyj zaufanej instalacji OpenRGB z lokalnym serwerem SDK na porcie 6742 i ponownie otwórz panel.

## Kontrola bez wysyłania ustawień

Testy zwykłe korzystają z lokalnych atrap protokołu. Dodatkowe testy można uruchomić przy dostępności odpowiednich plików opisanych w kodzie. Test `real_server_without_hardware` uruchamia serwer z `--nodetect`. Test `official_archive_roundtrip` weryfikuje prawdziwy ZIP i lokalną kopię. Test `verify_local_release_without_installation` korzysta z pliku wskazanego przez `NGINE_PAWNIO_SETUP` i nie uruchamia instalatora. Żaden z tych wyników nie potwierdza działania RGB na konkretnej rewizji sprzętu.
