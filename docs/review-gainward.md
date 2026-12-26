# Gainward i Palit • wykrywanie, telemetria i oświetlenie

## Co określa identyfikator

Pole `pci.sub_device_id` ma postać `0xssssvvvv`. Ostatnie cztery cyfry szesnastkowe określają producenta podsystemu według [formatu PCI](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/identifiers-for-pci-devices). Rozpoznawane wartości to [10B0 dla Gainward](https://pcisig.com/membership/member-companies?combine=&order=field_vendor_id&page=2&sort=asc) i [1569 dla Palit](https://kernel.googlesource.com/pub/scm/utils/pciutils/pciutils.git/%2B/5371aab4803635ddb5d1f53eeade17a598352593/pci.ids). Obca karta NVIDIA jest pomijana. Brak czytelnego identyfikatora uniemożliwia przypisanie.

Producent wyświetlany na podstawie tego pola pochodzi z danych zgłoszonych przez kartę i sterownik. Po zmianie VBIOS na pochodzący z innej karty może się różnić od marki na obudowie. Nie wolno na tej podstawie dobierać charakterystyki wentylatorów, limitów mocy ani sposobu sterowania diodami.

## RTX 5070 Ti z BIOS-em innego producenta

Dla układu NVIDIA `10DE:2C05` i podsystemu `1569:F320` panel pokazuje grupę **Gainward / Palit** i profil BIOS-u **Palit GameRock**. Jeśli na obudowie widnieje Gainward, można włączyć **Oznacz jako Gainward** w zakładce **Etykieta**. Etykieta zależy od adresu PCI i nie zmienia działania sterownika. Sam podsystem `1569:F320` występuje też w RTX 5080, dlatego integracja sprawdza oba identyfikatory w [tabeli PCI OpenRGB 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/pci_ids/pci_ids.h).

[Detektor OpenRGB 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/PalitGPUController/PalitGPUControllerDetect.cpp) szuka tego wariantu pod nazwą `Palit GeForce RTX 5070 Ti GameRock`. Używa [interfejsu NVIDIA w Windows](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/i2c_smbus/Windows/i2c_smbus_nvapi.cpp) i dodatkowo sprawdza odpowiedź kontrolera. Dlatego działająca telemetria i zgodne PCI nie gwarantują sterowania światłami. Efekty pojawiają się na stronie karty tylko wtedy, gdy serwer zgłosi jej kontroler.

## Dostępne interfejsy

| Interfejs | Zakres i decyzja |
|---|---|
| [NVIDIA System Management Interface](https://docs.nvidia.com/deploy/nvidia-smi/index.html) | Jedno zapytanie do systemowego `nvidia-smi.exe` zwraca nazwę, identyfikatory i adres PCI, temperaturę układu i pamięci, obciążenie, wysterowanie wentylatora w procentach, pobór i limit mocy, zegary, przyczynę ich obniżenia i użycie pamięci. Gdy starszy sterownik nie zna części kolumn, hub ponawia krótsze zapytanie. Niedostępne pomiary są opcjonalne. Program nie dostarcza kopii narzędzia NVIDIA. |
| [Windows DXGI](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ns-dxgi-dxgi_adapter_desc1) | Gdy narzędzie nie jest dostępne w System32 lub nie zwraca pasującej karty, Windows może udostępnić jej nazwę i identyfikatory PCI. Wtedy nie ma pomiarów ani przypisania etykiety, bo DXGI nie podaje adresu magistrali pozwalającego odróżnić dwie takie same karty. |
| [NVML](https://docs.nvidia.com/deploy/nvml-api/latest/api/group__nvmlDeviceQueries.html) | Dobra ścieżka rozwoju dla częstych pomiarów. NVIDIA zaleca bibliotekę dla stabilności API między wydaniami sterownika. Obecna implementacja ogranicza osobny proces do odczytu na żądanie. |
| [EXPERTool](https://www.gainward.com/main/download.php?lang=en) | Oficjalne narzędzie producenta. W publicznej ofercie nie znaleziono udokumentowanego SDK do uniwersalnego sterowania światłami przez aplikacje trzecie. Integracja nie bundluje EXPERTool ani jego sterowników. |
| [ARGB SYNC](https://www.gainward.com/main/argbsync/index.php) | Dla wybranych modeli producent opisuje synchronizację z płytą główną lub kontrolerem ARGB po aktywacji w EXPERTool. Jest to osobna ścieżka sprzętowa. Dostępność telemetrii nie potwierdza obsługi ARGB. |
| [OpenRGB](https://github.com/CalcProgrammer1/OpenRGB/blob/master/Controllers/PalitGPUController/PalitGPUControllerDetect.cpp) | Wersja 1.1 obsługuje m.in. Gainward RTX 3070 Phantom i RTX 3080 Phoenix. RTX 5070 Ti z oryginalnym profilem Gainward Phoenix lub Phoenix-S znajduje się w późniejszym kodzie projektu. [Światła łączą się same](rgb.md) po wykryciu karty. |

[Sterownik OpenRGB Palit v2](https://github.com/CalcProgrammer1/OpenRGB/blob/master/Controllers/PalitGPUController/RGBController_PalitGPUv2.cpp) raportuje wspólne pole producenta także dla wariantów Gainward i PNY. Dlatego filtr wymaga typu GPU, co najmniej jednej diody i nazwy zaczynającej się od marki Gainward albo Palit. Dwie karty Palit sterownik zgłasza jako `NVIDIA GeForce RTX 2060 SUPER` i `NVIDIA GeForce RTX 2080 SUPER`. Filtr przyjmuje dokładnie te nazwy i tylko z producentem Palit. PNY i kontroler o niejednoznacznej nazwie są pomijane. Telemetria i lista kontrolerów powstają niezależnie. Aplikacja nie wysyła surowych komend do SMBus, nie modyfikuje VBIOS i nie ustawia zegarów.

## Gdy działa OpenRGB użytkownika

Na sprawdzonym komputerze OpenRGB działa jako usługa Windows i zgłasza płytę B550 oraz klawiaturę SteelSeries, ale nie kartę Palit. W takim układzie płytą steruje serwer użytkownika, a karta dostaje [własny serwer](rgb.md#openrgb-użytkownika) z samymi detektorami Palit i Gainward. Lista pochodzi z odczytu bez zmiany ustawień. Tego podziału nie uruchomiono jeszcze na sprzęcie.

## Wbudowane efekty

Panel pozwala wybrać efekt karty, jego jasność, tempo, kierunek i kolory. Listę podaje [sterownik Palit w OpenRGB](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/PalitGPUController). Kontrolery Palit i Gainward **nie mają znanego polecenia zapisu**. Efekt znika po wyłączeniu zasilania, a panel opisuje go jako tymczasowy i pokazuje **Zastosuj** zamiast zapisu.

Hub włącza teraz także detektory Palit GTX 1060–1080 Ti, Gainward GTX 1080 i 1080 Ti Phoenix, obu kart zgłaszanych pod nazwą NVIDIA oraz `Nvidia NvAPI Illumination`. Dla serii GTX 10xx dostępne są tylko kolory diod. Ostatni detektor [korzysta z interfejsu NVIDIA](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/NVIDIAIlluminationController) i znajduje też karty innych marek, które filtr odrzuca. Nie podaje adresu karty, więc dwie jednakowe karty blokują zapis.

## Zakres sprawdzenia

Sprawdzono rzeczywisty format odpowiedzi odczytu w Windows, w tym ułamkową temperaturę. Testy parsera korzystają z lokalnych danych przykładowych, obejmują równoczesną obecność obu marek i innego GPU, niedostępne pomiary, uszkodzone wiersze i filtr kontrolerów. Nie wykonano testu fizycznej zmiany koloru. Sygnał wentylatora w procentach nie określa liczby obrotów na minutę.
