# GigaNgine — GIGABYTE i AORUS

## Zakres integracji

GigaNgine wyświetla lokalnie odczytany model płyty głównej i nazwy adapterów graficznych z podsystemem GIGABYTE. Do sterowania kolorem służy opcjonalny lokalny serwer [OpenRGB SDK](https://openrgb.org/sdk.html). GigaNgine oraz GainNgnie korzystają z jednego klienta w [rdzeniu](../core/runtime/src/openrgb.rs).

Wybierz **Steruj podświetleniem**. [Wspólny moduł](rgb.md) uruchamia serwer albo korzysta z istniejącego. Po wybraniu koloru wyślij go do konkretnego kontrolera. SDK v1 nie potwierdza fizycznego zapalenia diod. Integracja nie zapisuje profilu na stałe.

Bez serwera SDK można nadal odczytać modele z Windows. Wpis z nazwą karty graficznej lub płyty nie oznacza dostępności podświetlenia. Instalacja opcjonalnego PawnIO wymaga zgody użytkownika i UAC. GigaNgine bezpośrednio nie steruje SMBus, nie zmienia BIOS-u, napięć, zegarów ani wentylatorów.

## Sprawdzone źródła i ograniczenia

- Producent opisuje [RGB Fusion 2.0](https://www.gigabyte.com/microsite/512/rgb2.html), [listę urządzeń](https://www.gigabyte.com/microsite/512/support.html) i [Control Center](https://www.gigabyte.com/us/Consumer/Software/GIGABYTE-Control-Center). Wymienia m.in. płyty X670, B650 i Z790 oraz karty RTX 30, RTX 40 i RX 6000. Zgodność z programem producenta nie przesądza o zgodności z OpenRGB.
- [RGB Fusion SDK](https://www.gigabyte.com/us/mb/rgb/sdk) opisuje sterowanie podświetleniem płyt głównych. Na publicznej stronie nie potwierdzono zasad redystrybucji bibliotek ani obsługi całego sprzętu GCC. Pakiet NGineHub nie zawiera tych bibliotek ani kopii OpenRGB. Własny klient korzysta z [opisanego protokołu sieciowego](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/master/Documentation/OpenRGBSDK.md).
- Odczyt płyty korzysta z pól `BaseBoardManufacturer` i `BaseBoardProduct` w rejestrze Windows. Dla kart graficznych sprawdzamy [DXGI_ADAPTER_DESC1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ns-dxgi-dxgi_adapter_desc1) i [identyfikator producenta podsystemu PCI](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/identifiers-for-pci-devices) [1458](https://devicehunt.com/view/type/pci/vendor/1458). Opis DXGI może zawierać tylko model układu graficznego.
- Wybór urządzenia RGB wymaga marki GIGABYTE lub AORUS w polu producenta. Przy pustym polu albo oznaczeniu ITE marka musi występować w nazwie kontrolera. Sam układ ITE, nazwa magistrali lub dopisek o kompatybilności z RGB Fusion nie wystarcza.

## Weryfikacja bez sprzętu

Testy korzystają z atrap serwera na losowych portach pętli zwrotnej. Sprawdzają negocjację wersji, kodowanie kolorów, wybór jednego urządzenia, zmianę listy, duplikaty, ucięte raporty, nieprawidłowe nagłówki i przekroczenie limitów. Klient ogranicza czas operacji do 2 sekund, pojedynczą odpowiedź do 1 MiB, całą sesję do 4 MiB danych, liczbę kontrolerów do 64 i liczbę LED na kontroler do 8192.

Przed wysyłką ponownie pobiera opis urządzenia i porównuje nazwę, producenta, położenie, typ oraz liczbę LED. Dwa identyczne opisy blokują zapis. W SDK v1 indeks może zmienić się tuż po ostatnim odczycie, dlatego podczas zmiany koloru nie należy przeprowadzać ponownego wykrywania urządzeń. Brak testu na fizycznej płycie lub karcie.
