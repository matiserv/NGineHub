# GigaNgine — GIGABYTE i AORUS

## Zakres integracji

GigaNgine wyświetla model płyty głównej i nazwy adapterów graficznych z podsystemem GIGABYTE. Odczyty pochodzą z Windows i działają bez serwera RGB. GigaNgine i GainNgnie korzystają ze wspólnego [klienta SDK](../core/runtime/src/openrgb.rs) oraz osobnych sesji OpenRGB.

Światła [łączą się same](rgb.md) po wykryciu sprzętu. Gdy działa OpenRGB użytkownika i widzi płytę lub kartę GIGABYTE, hub dołącza do jego serwera na porcie `6742`. W innym przypadku uruchamia zweryfikowaną kopię OpenRGB 1.1 na wolnym porcie lokalnym. W obu sytuacjach sprawdza właściciela połączenia. Aplikacja sprawdza też tryb i odpowiedź serwera, ale nie odczytuje fizycznego stanu diod. Klatki efektów nie trafiają do pamięci urządzenia. We własnej sesji można w niej zapisać tylko wbudowany efekt.

Wpis z nazwą karty graficznej lub płyty nie oznacza dostępności podświetlenia. Instalacja opcjonalnego PawnIO wymaga zgody użytkownika i UAC. GigaNgine bezpośrednio nie steruje SMBus, nie zmienia BIOS-u, napięć, zegarów ani wentylatorów.

## Wbudowane efekty i zapis w urządzeniu

Każdy kontroler ma ten sam panel ustawień co w pozostałych integracjach: efekt, jasność, tempo, kierunek i kolory. Listę i zakresy podaje sterownik OpenRGB danego urządzenia. Hub zmienia efekt dopiero po kliknięciu, odczytuje go z serwera i porównuje. Szczegóły są w [opisie podświetlenia](rgb.md).

| Urządzenie | Co zostaje w pamięci |
|---|---|
| Płyty RGB Fusion 2 USB | Każdy efekt poza kolorami diod. Pamięć muszą mieć sam układ i firmware |
| Karty RGB Fusion i RGB Fusion 2 | Każdy efekt, dla którego sterownik OpenRGB podaje ręczny zapis. W RGB Fusion 2 wyjątkiem jest cykl kolorów |
| Chłodzenie ATC800, obudowa C300 GLASS, laptopy 15BKF i 17X | OpenRGB podaje zapis automatyczny. Hub nie może go potwierdzić, więc opisuje zmianę jako tymczasową |
| Płyty przez SMBus i SuperIO, pamięć RAM, WATERFORCE X II, mysz M2, klawiatura K9 Optical | Nic. Nie ma znanego polecenia zapisu |

Zapis widać w panelu jako **Zapisz w urządzeniu**. Przy aktywnym efekcie, którego hub nie zapisał w bieżącej sesji, panel uprzedza, że nie wiadomo, czy urządzenie go pamięta. Potwierdzenie pochodzi z serwera OpenRGB, bo kontrolery nie odsyłają zapisanego efektu.

## Dodatkowe modele

- Przez OpenRGB: chłodzenia [ATC800](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteAorusCPUCoolerController) i [WATERFORCE X II 360](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteCastor3Controller), obudowa C300 GLASS, mysz M2 oraz klawiatury i paski świetlne [laptopów AORUS 15BKF i 17X](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteAorusLaptopController). Chłodzenia i obudowa są w menu wśród pasków i akcesoriów świetlnych. Skan rozpoznaje je po numerach USB `1044:7A42`, `0414:7A5E` i `1044:7A30`, więc ich światła łączą się same także bez płyty i karty GIGABYTE.
- Bez OpenRGB: klawiatura **AORUS K9 Optical** (`1044:7A35`). [Opis protokołu](https://github.com/Igoryok95/signalrgb-aorus-k9/blob/main/docs/protocol.md) powstał z nagrań USB. Hub wysyła tylko nagrane polecenia: stały kolor, oddychanie, tęczową falę, kręgi i rozbłysk po naciśnięciu. Drugie tempo jest znane tylko dla fali. Klawiatura potwierdza numer polecenia, ale nie podaje bieżącego efektu.
- Mysz M2 podaje w OpenRGB 1.1 kolor i jednocześnie limit zera kolorów. Serwer odrzuca takie efekty, dlatego nie ma ich na liście.
- Detektor SuperIO `Gigabyte RGB` obsługuje tylko płyty **X570 UD** i **Z390 DESIGNARE-CF**, ale [wysyła polecenia do układu](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteSuperIORGBController), zanim sprawdzi model. Hub włącza go wyłącznie na tych dwóch płytach i tylko bez kontrolera USB. Obok OpenRGB użytkownika ten detektor jest wyłączony.
- Pominięto pierwszą generację WATERFORCE X (`1044:7A4D`). Publiczne opisy są niepełne i różnią się kolejnością kolorów.

## B550 GAMING X V2

Na sprawdzonym komputerze kontroler RGB Fusion 2 pracuje przez HID USB `048D:5702`. Ma stronę użycia `FF89` i użycie `00CC`, zgodnie z [detektorem OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/GigabyteRGBFusion2USBControllerDetect.cpp#L18-49). Do tej ścieżki nie potrzeba PawnIO. Oznaczenie USB HID w panelu pochodzi z bieżącej listy PnP.

Wcześniejszy profil OpenRGB 1.0rc2 zawierał 14 diod na wyjściu `D_LED2 Top`. [Układ stref OpenRGB 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/GigabyteFusion2USB_Devices.cpp) przypisuje tej płycie układ 24, z krótszymi nazwami i zmienioną kolejnością. [Sterownik RGB Fusion 2 USB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/RGBController_GigabyteRGBFusion2USB.cpp#L1298-1313) pomija wyjścia o zerowej długości. Wcześniej prywatna sesja zaczynała z pustymi wyjściami.

[Moduł stref](../core/runtime/src/openrgb/zones.rs) przenosi rozmiar `D_LED2 Top` do `D_LED2` po sprawdzeniu zgodności modelu i ścieżki HID. Liczba 14 pochodzi z konkretnej konfiguracji użytkownika i nie jest ustawieniem domyślnym dla tej płyty. [Magistrala ARGB](https://openrgb.org/resize.html) nie raportuje liczby podłączonych diod. Bez danych o rozmiarze złącza sterowanie tym wyjściem może pozostać niedostępne.

## Sprawdzone źródła i ograniczenia

- Producent opisuje [RGB Fusion 2.0](https://www.gigabyte.com/microsite/512/rgb2.html), [listę urządzeń](https://www.gigabyte.com/microsite/512/support.html) i [Control Center](https://www.gigabyte.com/us/Consumer/Software/GIGABYTE-Control-Center). Wymienia m.in. płyty X670, B650 i Z790 oraz karty RTX 30, RTX 40 i RX 6000. Zgodność z programem producenta nie przesądza o zgodności z OpenRGB.
- [RGB Fusion SDK](https://www.gigabyte.com/us/mb/rgb/sdk) opisuje sterowanie podświetleniem płyt głównych. Na publicznej stronie nie potwierdzono zasad redystrybucji bibliotek ani obsługi całego sprzętu GCC. Pakiet NGineHub nie zawiera tych bibliotek ani kopii OpenRGB. Własny klient korzysta z [protokołu sieciowego wydania 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Documentation/OpenRGBSDK.md).
- Odczyt płyty korzysta z pól `BaseBoardManufacturer` i `BaseBoardProduct` w rejestrze Windows. Dla kart graficznych sprawdzamy [DXGI_ADAPTER_DESC1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ns-dxgi-dxgi_adapter_desc1) i [identyfikator producenta podsystemu PCI](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/identifiers-for-pci-devices) [1458](https://devicehunt.com/view/type/pci/vendor/1458). Opis DXGI może zawierać tylko model układu graficznego.
- Wybór urządzenia RGB wymaga marki GIGABYTE lub AORUS w polu producenta. Przy pustym polu albo oznaczeniu ITE marka musi występować w nazwie kontrolera. Sam układ ITE, nazwa magistrali lub dopisek o kompatybilności z RGB Fusion nie wystarcza.

## Weryfikacja bez sprzętu

Testy korzystają z atrap serwera na wolnych portach pętli zwrotnej. Sprawdzają negocjację wersji, wybór urządzenia, zmianę listy, duplikaty, wybór trybu, porównanie kolorów z buforem serwera, kilka klatek na jednym połączeniu, ucięte raporty, błędne nagłówki i przekroczenie limitów. Dodatkowe przypadki obejmują opóźnioną detekcję, złą tożsamość procesu oraz migrację liczby LED ze starszego formatu. Klient ogranicza pojedynczą operację do 2 sekund, odpowiedź do 1 MiB, sumę odpowiedzi w operacji do 4 MiB, liczbę kontrolerów do 64 i liczbę LED na kontroler do 8192.

Przed wysyłką klient ponownie pobiera opis urządzenia i porównuje nazwę, producenta, położenie, typ oraz liczbę LED. Dwa identyczne opisy blokują zapis. Indeks w SDK może zmienić się tuż po ostatnim odczycie, dlatego podczas zmiany koloru nie należy przeprowadzać ponownego wykrywania urządzeń. Test odczytu starszego profilu potwierdził liczbę diod. Reakcja fizycznej płyty i karty pozostaje niezweryfikowana.
