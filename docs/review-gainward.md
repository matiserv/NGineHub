# Gainward i Palit • wykrywanie, telemetria i oświetlenie

## Co określa identyfikator

Pole `pci.sub_device_id` ma postać `0xssssvvvv`. Ostatnie cztery cyfry szesnastkowe określają producenta podsystemu według [formatu PCI](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/identifiers-for-pci-devices). Rozpoznawane wartości to [10B0 dla Gainward](https://pcisig.com/membership/member-companies?combine=&order=field_vendor_id&page=2&sort=asc) i [1569 dla Palit](https://kernel.googlesource.com/pub/scm/utils/pciutils/pciutils.git/%2B/5371aab4803635ddb5d1f53eeade17a598352593/pci.ids). Obca karta NVIDIA jest pomijana. Brak czytelnego identyfikatora uniemożliwia przypisanie.

Producent wyświetlany na podstawie tego pola pochodzi z danych zgłoszonych przez kartę i sterownik. Po zmianie VBIOS na pochodzący z innej karty może się różnić od marki na obudowie. Nie wolno na tej podstawie dobierać charakterystyki wentylatorów, limitów mocy ani sposobu sterowania diodami.

## Dostępne interfejsy

| Interfejs | Zakres i decyzja |
|---|---|
| [NVIDIA System Management Interface](https://docs.nvidia.com/deploy/nvidia-smi/index.html) | Jedno zapytanie do systemowego `nvidia-smi.exe` zwraca nazwę, adres PCI, temperaturę, obciążenie, wysterowanie wentylatora w procentach, pobór mocy i użycie pamięci. Niedostępne pomiary są opcjonalne. Program nie dostarcza kopii narzędzia NVIDIA. Starsze instalacje z narzędziem wyłącznie poza System32 nie są wykrywane. |
| [NVML](https://docs.nvidia.com/deploy/nvml-api/latest/api/group__nvmlDeviceQueries.html) | Dobra ścieżka rozwoju dla częstych pomiarów. NVIDIA zaleca bibliotekę dla stabilności API między wydaniami sterownika. Obecna implementacja ogranicza osobny proces do odczytu na żądanie. |
| [EXPERTool](https://www.gainward.com/main/download.php?lang=en) | Oficjalne narzędzie producenta. W publicznej ofercie nie znaleziono udokumentowanego SDK do uniwersalnego sterowania światłami przez aplikacje trzecie. Integracja nie bundluje EXPERTool ani jego sterowników. |
| [ARGB SYNC](https://www.gainward.com/main/argbsync/index.php) | Dla wybranych modeli producent opisuje synchronizację z płytą główną lub kontrolerem ARGB po aktywacji w EXPERTool. Jest to osobna ścieżka sprzętowa. Dostępność telemetrii nie potwierdza obsługi ARGB. |
| [OpenRGB](https://github.com/CalcProgrammer1/OpenRGB/blob/master/Controllers/PalitGPUController/PalitGPUControllerDetect.cpp) | Projekt obsługuje konkretne warianty, m.in. Gainward RTX 3070 Phantom, RTX 3080 Phoenix i RTX 5070 Ti Phoenix. Wybierz **Steruj podświetleniem**, aby [uruchomić obsługę RGB](rgb.md). Wymagany jest kontroler widoczny w lokalnym serwerze SDK. Rozpoznanie w źródłach nie potwierdza dostępności w konkretnej wersji instalacji. |

[Sterownik OpenRGB Palit v2](https://github.com/CalcProgrammer1/OpenRGB/blob/master/Controllers/PalitGPUController/RGBController_PalitGPUv2.cpp) raportuje wspólne pole producenta także dla wariantów Gainward i PNY. Dlatego filtr wymaga typu GPU, co najmniej jednej diody i nazwy zaczynającej się od marki Gainward albo Palit. PNY i kontroler o niejednoznacznej nazwie są pomijane. Telemetria i lista kontrolerów powstają niezależnie. Aplikacja nie wysyła surowych komend do SMBus, nie modyfikuje VBIOS i nie ustawia zegarów.

## Zakres sprawdzenia

Sprawdzono rzeczywisty format odpowiedzi odczytu w Windows, w tym ułamkową temperaturę. Testy parsera korzystają z lokalnych danych przykładowych, obejmują równoczesną obecność obu marek i innego GPU, niedostępne pomiary, uszkodzone wiersze i filtr kontrolerów. Nie wykonano testu fizycznej zmiany koloru. Sygnał wentylatora w procentach nie określa liczby obrotów na minutę.
