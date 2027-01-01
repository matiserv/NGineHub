<p align="center"><a href="README.md" lang="en">English</a> · <strong>Polski</strong></p>

<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/nginehub-logo.svg">
    <img src="docs/images/nginehub-logo.png" width="353" alt="NGineHub">
  </picture>
</h1>

<p align="center">
  <strong>Jedna aplikacja do obsługi klawiatury, myszy, słuchawek i podświetlenia komputera.</strong><br>
  Rozmieść sprzęt na mapie, połącz podświetlenie urządzeń różnych marek i ustaw balans między grą a rozmową.
</p>

<p align="center">
  <a href="https://github.com/matiserv/NGineHub/releases"><strong>Pobierz na Windows i Linuksa</strong></a> ·
  <a href="docs/v0.5.1.md">Nowości w v0.5.1</a> ·
  <a href="docs/linux.md">Instrukcja dla Linuksa</a> ·
  <a href="#sprzęt">Sprzęt</a> ·
  <a href="#studio-rgb">Studio RGB</a> ·
  <a href="#audio-i-chatmix">Audio</a> ·
  <a href="#sdk">SDK</a> ·
  <a href="https://github.com/matiserv/NGineHub/wiki">Wiki</a> ·
  <a href="https://discord.gg/j3SacK3XWX">Discord</a> ·
  <a href="https://github.com/matiserv/NGineHub/issues/new/choose">Zgłoś błąd</a>
</p>

![Układ 2D w Studio RGB z dwiema myszami Rival 5 po bokach klawiatury Apex 7 TKL, słuchawkami u góry i podzespołami komputera po prawej](docs/images/layout-pl.png)

<p align="center"><em>Dwie myszy Rival 5 w podglądzie. Po włączeniu efektu „Fala od kliknięcia” każda z nich może wysłać falę ze swojego miejsca na mapie.</em></p>

| System | [Pobierz NGineHub](https://github.com/matiserv/NGineHub/releases) |
| --- | --- |
| Windows x64 | `NGineHub-Setup-x64.exe` lub `NGineHub-portable-x64.zip` · [Lista urządzeń i zakres testów](checked.md) |
| Debian 13 x86_64 | `NGineHub-linux-debian13-x64.tar.gz` · [Wersja eksperymentalna](#linux) |
| Fedora x86_64 | `NGineHub-linux-fedora-x64.tar.gz` · [Wersja eksperymentalna](#linux) |
| Arch Linux x86_64 | `NGineHub-linux-arch-x64.tar.gz` · [Wersja eksperymentalna](#linux) |

## Pierwsze uruchomienie

> [!WARNING]
> **Ryzyko uszkodzenia sprzętu**
>
> Korzystasz z NGineHub i jego integracji na własne ryzyko. W zakresie dozwolonym przez prawo twórcy projektu nie odpowiadają za uszkodzenie ani zniszczenie sprzętu spowodowane działaniem oprogramowania.

### Windows

1. Wybierz paczkę na [stronie wydań](https://github.com/matiserv/NGineHub/releases). Przed instalacją możesz ją zweryfikować zgodnie z instrukcją **Sprawdź pobraną paczkę dla Windows** poniżej. Uruchom `NGineHub-Setup-x64.exe` dla bieżącego użytkownika albo rozpakuj **całe** archiwum `NGineHub-portable-x64.zip` w zapisywalnym katalogu i otwórz `nginehub.exe`. Wersje rozwojowe znajdziesz w artefaktach udanych [kompilacji Windows](https://github.com/matiserv/NGineHub/actions/workflows/windows.yml).
2. Domyślnie program działa po polsku. Na pasku tytułu możesz też wybrać angielski, niemiecki lub francuski.
3. W sekcji **Urządzenia** w menu po lewej wybierz nazwę swojego sprzętu. Kliknij miniaturę obok nazwy, żeby powiększyć rysunek. Po wybudzeniu urządzenia bezprzewodowego naciśnij **F5**.
4. Otwórz **Studio RGB → Układ 2D** i przeciągnij urządzenia na właściwe miejsca. Wybierz **Podgląd fali**, żeby zobaczyć falę biegnącą od klawisza **W** bez wysyłania efektu na sprzęt.

[Aktualizacje](docs/updates.md) · [Wszystkie poradniki](docs/README.md) · [Budowanie ze źródeł](#budowanie-i-testy) · [Licencje](#licencje)

<details>
<summary><strong>Sprawdź pobraną paczkę dla Windows</strong></summary>

Pobierz paczkę oraz `SHA256SUMS.txt` z tego samego wydania. Pliki Windows nie mają podpisu Authenticode, więc system może ostrzec o nieznanym wydawcy. Otwórz PowerShell w folderze z pobranymi plikami. Dla wersji przenośnej ustaw `$file` na `'NGineHub-portable-x64.zip'`.

```powershell
$file = 'NGineHub-Setup-x64.exe'
(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
gh attestation verify $file --repo matiserv/NGineHub
```

Porównaj wyświetloną sumę SHA-256 z wartością przy nazwie pobranego pliku w `SHA256SUMS.txt`. Ostatnie polecenie używa [GitHub CLI](https://cli.github.com/) do sprawdzenia poświadczenia kompilacji GitHub i ustalenia repozytorium, procesu budowania oraz rewizji kodu. Jeśli suma się różni lub weryfikacja się nie powiedzie, nie uruchamiaj pliku. [Aktualizator Windows](docs/updates.md) automatycznie sprawdza rozmiar i sumę instalatora. Poświadczenie sprawdzasz samodzielnie.

</details>

### Linux

Pobierz archiwum dla swojej dystrybucji oraz `SHA256SUMS.txt`. Sprawdź [wymagane biblioteki i sterownik Vulkan](docs/linux.md#runtime-requirements), a następnie [sumę archiwum i poświadczenie GitHub](docs/linux.md#verify-the-archive). Uruchom program w sesji X11 lub Wayland jako zwykły użytkownik. Przykład dotyczy Debiana 13. W przypadku Fedory lub Arch Linuksa zamień `debian13` na `fedora` lub `arch` w obu poleceniach.

```sh
tar -xzf NGineHub-linux-debian13-x64.tar.gz
cd NGineHub-0.5.1-linux-debian13-x64
./nginehub
```

Wersja eksperymentalna zawiera [14 paneli integracji](docs/linux.md#devices-and-lighting), edytor biurka i lokalne API. Moduł audio, globalne makra i przechwytywanie ekranu działają tylko w Windows. Zobacz [instalację dla bieżącego użytkownika](docs/linux.md#optional-desktop-launcher), [opcjonalne reguły udev](docs/linux.md#hid-permissions) i [ograniczenia wersji linuksowej](docs/linux.md#remaining-platform-work).

## Co gdzie znajdziesz

![Dashboard z podglądem Studio RGB, wskaźnikami baterii i ładowania, szybkimi akcjami oraz odczytami obciążenia CPU, GPU i użycia pamięci](docs/images/dashboard-pl.png)

Kliknij **Edytuj pulpit** i w sekcji **Przypnij urządzenie** wybierz podłączony sprzęt, do którego chcesz mieć szybki dostęp. Przeciągnij nagłówek widżetu, żeby go przenieść, lub prawy uchwyt, żeby zmienić jego szerokość. Na pulpicie zmieścisz do 16 widżetów. W **Moich urządzeniach** kliknij **Wymagania** na karcie sprzętu, żeby sprawdzić połączenie, sterownik lub kontroler RGB.

| W menu po lewej | Do czego służy |
| --- | --- |
| **Dashboard** | Wspólne RGB, baterie, szybkie akcje, odczyty czujników i przypięte urządzenia. W Windows na dole znajdziesz przycisk **Sprawdź aktualizacje**. |
| **Urządzenia** | Osobna pozycja dla każdego rozpoznanego urządzenia. Na jego stronie są ustawienia, podświetlenie, przypisania i bateria, zależnie od możliwości modelu. |
| **Studio RGB** | [Wspólne efekty, profile, grupy i układ 2D](#studio-rgb). |
| **Ekrany** | [Układy dla wyświetlaczy LCD i OLED](#screenngine-i-ekrany-lcd-oraz-oled). |
| **Klipy** | [Nagrywanie gry, przycinanie klipów i miks dźwięku](#momentsngine-i-klipy-z-gier) w Windows. |
| **Nakładka** | [Wydajność gry i komputera, bateria i stan klipów](#nakładka-i-monitorowanie-w-grze) w Windows. |
| **Profile gier** | Przypisania do aplikacji i profile z pamięci urządzeń na jednej liście. |
| **Makra** | [Skróty dla dowolnej klawiatury i makra urządzeń](#makra). |
| **Audio** | [Mikser, korektor, mikrofon i ChatMix](#audio-i-chatmix) w Windows. |
| **Integracje** | Panele producentów, światła w sieci domowej i [integracje zewnętrzne](#sdk). |
| **Ustawienia** | Autostart, strefy i wyjścia RGB, baterie i powiadomienia, [NgineApp](#ngineapp-na-androida), dostęp innych programów, raport o problemie. |

## NgineApp na Androida

W Windows otwórz **Ustawienia → NgineApp**, wybierz prywatny adres IP komputera w sieci telefonu i kliknij **Włącz połączenia → Dodaj telefon**. W osobnej aplikacji NgineApp na Androidzie 9 lub nowszym zeskanuj kod QR. Porównaj kody i zatwierdź uprawnienia na PC. Każdy telefon możesz odłączyć osobno. Hub może pozostać w zasobniku. Starsze API HTTP może pozostać wyłączone.

Widoki prosty i zaawansowany zachowują wspólny szkic. Telefon pobiera katalog efektów RGB i klatki podglądu z komputera. Zobacz [instrukcję parowania, edycji i odzyskiwania zmian](docs/ngineapp.md).

## Sprzęt

Znajdź swój model na [liście urządzeń dla Windows](checked.md). Katalog v0.5.1 zawiera **1834 nazwy**. Dla 10 pozycji potwierdzono działanie na sprzęcie, dla 1718 przewidujemy obsługę, a 106 program tylko rozpoznaje. Obsługa może ograniczać się do odczytu baterii. Sprawdź [zmiany w obsłudze USB w 0.4.4](docs/v0.4.4.md#what-the-usb-tests-cover) oraz [dotychczasowe funkcje i ograniczenia](docs/v0.4.3.md) swojego wariantu.

### Klawiatury i myszy

Na [zgodnej klawiaturze](docs/keyboard-controls.md) otwórz zakładkę **Reakcja**. Wybierz jeden klawisz, grupę lub cały zestaw WASD. Na wykresie sprawdzisz punkt aktywacji i odległości Rapid Trigger. Na [Wooting ARM](docs/review-wooting.md#dks-and-socd) przypiszesz akcje do różnych głębokości wciśnięcia i wybierzesz, który z dwóch wciśniętych klawiszy ma pierwszeństwo.

![Wykres skoku i ustawienia reakcji klawisza na symulowanej klawiaturze](docs/images/ux/0.5.1/pl-response.png)

W profilu Windows przypisz [DPI Shift](docs/dpi-shift.md), żeby zmieniać czułość myszy na czas przytrzymania przycisku. Możesz też [ustawić gesty i przełączać warstwy](docs/razer-profiles.md#mouse-gestures-and-dpi-shift).

W sekcji **Analogowe osie Xbox** przypisz klawisze do drążków i spustów. Wybierz **Sprawdź nacisk przez 10 s**, by sprawdzić reakcję osi bez wysyłania danych do gry. Sterowanie w grze wymaga [osobno zainstalowanego sterownika](docs/keyboard-controls.md#analogue-xbox-axes-on-windows). NGinePad jest jeszcze w fazie rozwoju.

![Przypisania i zakres ruchu analogowych osi Xbox w przykładowym profilu klawiatury](docs/images/ux/0.5.1/pl-axes.png)

### Grafiki urządzeń

![Rysunki w NGineHub przedstawiają klawiaturę Thor 230, sześć myszy, mikrofon Alias, głośniki Arena 7, słuchawki Kraken Kitty V2 Pro, kierownicę G923 i podkładkę QcK Prism](docs/images/devices.png)

W [wykazie grafik](docs/device-artwork.csv) znajdziesz 1696 wpisów i 552 lokalne pliki SVG. Kilka nazw występuje w więcej niż jednej kategorii sprzętu. Pokrewne modele mogą korzystać z tego samego rysunku, więc kształt obudowy i położenie przycisków mogą się różnić między wersjami. W [przeglądzie ilustracji](docs/artwork-review/README.md) znajdziesz modele odniesienia i zdjęcia porównawcze.

Panel urządzenia nakłada na rysunek układ klawiszy i zaznacza obsługiwane przyciski oraz strefy podświetlenia. Jeden punkt może oznaczać całą strefę. Jeśli brakuje dokładnej mapy diod, Studio RGB może pokazać próbkę koloru.

### Testy USB

Dla **45 ze 117 modeli** objętych [przeglądem USB](docs/usb-117.csv) publiczne nagrania, ich fragmenty lub dzienniki HID pozwoliły sprawdzić wybrane polecenia i odpowiedzi bez sprzętu. Czasem test obejmuje tylko jedną operację. Oceny na liście urządzeń pozostały bez zmian.

- [Testy podświetlenia klawiatur](docs/usb-razer-genesis.md) sprawdzają poprawione polecenia wysyłania kolorów do rzędów klawiszy w modelach Razer Huntsman Mini i Huntsman V2 Analog.
- [Testy urządzeń Logitech, SteelSeries i ASUS](docs/usb-logitech-steel-asus.md) obejmują układ klawiatury G PRO, ustawienia przycisków i diod Rival 310 oraz odczyty baterii Chakram X.
- [Testy myszy Corsair](docs/usb-corsair.md) obejmują zmiany DPI w bieżącym profilu NIGHTSWORD RGB i przewodowej IRONCLAW RGB. Po odłączeniu zasilania ustawienia mogą zniknąć.

**Genesis Thor 230 TKL** (`331A:5020`) ma osobny test. Wszystkie 87 adresów diod zgadza się z publicznym opisem kontrolera. Oryginalne nagranie USB jest prywatne, dlatego testy korzystają z wygenerowanych raportów podświetlenia. Wersję Thor 230 Lite program tylko rozpoznaje.

[RGB na żywo w Thor 230 TKL](docs/review-genesis.md#live-colors) wymaga trybu **Static**. Przełączenie na ten tryb w programie Genesis zastępuje efekt zapisany w klawiaturze, więc najpierw zanotuj, którego używasz. Przed włączeniem wspólnego RGB zamknij OemDrv. NGineHub wysyła tymczasowe kolory i pozostawia zapisany tryb bez zmian.

### Panele integracji

Dalsza część poradnika dotyczy Windows. Wybierz urządzenie w bocznym menu. Jeśli podłączysz kilka urządzeń tej samej marki, możesz przełączać się między nimi. Każdą z 19 integracji możesz też uruchomić osobno. W tabeli znajdziesz opisy obsługiwanych modeli i ograniczeń.

Instalator tworzy tylko skrót do NGineHub w menu Start i opcjonalnie na pulpicie. Przy aktualizacji usuwa stare skróty integracji ze swojego folderu w menu Start. Samodzielne programy pozostają w katalogu instalacji.

W **Ustawienia → Ogólne → Uruchamiaj z Windows** są przełączniki dla NGineHub, każdej integracji i modułu Audio. Marki podłączonego sprzętu są na początku listy, ale pozostałe też możesz zmienić. Wbudowane integracje korzystają z jednego procesu w tle. Może on startować przy logowaniu, nawet gdy sam NGineHub się nie uruchamia. Zmiany działają od następnego logowania.

**Aktualizacja z 0.3.8 lub starszej wersji w Windows**

Integracja Logitech G nosi teraz nazwę **LogiNGine**. Panel uruchomisz przez `logingine.exe`, a silnik przez `logingine-engine.exe`. Instalator przenosi włączony autostart tej instalacji. Własne skróty i skrypty wymagają zmiany ścieżek.

Wersję przenośną rozpakuj do nowego folderu. Po zamknięciu poprzedniej wersji skopiuj pliki ustawień, w tym `lifengine.json`, obok nowych programów i w razie potrzeby ponownie włącz autostart. Dotychczasowe profile, makra i polecenie `nginehub.exe --only lifengine` nadal działają. Możesz też użyć `nginehub.exe --only logingine`.

| Marka | Integracja | Osobny program | Zakres obsługi |
| --- | --- | --- | --- |
| SteelSeries | SteelNGine | `steelngine.exe` | [Słuchawki, klawiatury, myszy, baterie, RGB i OLED](docs/review-steel.md) |
| HyperX | HyperNGine | `hyperngine.exe` | [Mikrofony, słuchawki, myszy, klawiatury i podkładki](docs/review-hyper.md) |
| Logitech G | LogiNGine | `logingine.exe` | [G502 HERO i G29 sprawdzone w Windows](checked.md#logitech) · [Kierownice, urządzenia HID++ i profile](docs/review-life.md) |
| Razer | RazeNGine | `razengine.exe` | [Profile, przyciski i makra](docs/razer-profiles.md) · [DPI, odpytywanie, tryb gry i pamięć myszy](docs/razer-settings.md) · [USB, RGB i paski LED](docs/review-razer.md) |
| GIGABYTE / AORUS | GigaNGine | `gigangine.exe` | [B550 AORUS ELITE V2 i RTX 3060 Ti sprawdzone w Windows](checked.md#gigabyte) · [Płyty główne, karty graficzne i kontrolery RGB](docs/review-gigabyte.md) |
| Gainward / Palit | GainNGine | `gainngine.exe` | [Pomiary GPU, oznaczenie modelu i podświetlenie](docs/review-gainward.md) |
| ASUS / ROG / TUF Gaming | AsuNGine | `asungine.exe` | [Myszy, klawiatury, słuchawki i podzespoły](docs/review-asus.md) |
| Corsair | CorsNGine | `corsngine.exe` | [Myszy, klawiatury, słuchawki i podkładki](docs/review-corsair.md) |
| Genesis | GeneNGine | `genengine.exe` | [Myszy, klawiatury i zestawy audio](docs/review-genesis.md) |
| Dark Project | DarkNGine | `darkngine.exe` | [Klawiatury z własną pamięcią](docs/review-dark.md) |
| Nubi / AJAZZ | NubiNGine | `nubingine.exe` | [Klawiatury z własną pamięcią i ekran AK820 Pro](docs/review-nubi.md) |
| MSI | MystNGine | `mystngine.exe` | [Podświetlenie płyt głównych, kart graficznych, monitorów i Vigor GK30 oraz myszy bezprzewodowe](docs/review-msi.md) · [Wyszukaj kod MS-](checked.md#msi) |
| Cooler Master | CoolNGine | `coolngine.exe` | [Klawiatury, myszy i kontrolery ARGB](docs/review-coolermaster.md) |
| Pozostałe urządzenia OpenRGB | rgbNgine | W hubie | [Automatyczne wykrywanie oświetlenia](docs/rgb.md#rgbngine) · włącz w **Integracjach**. Pierwszeństwo mają sterowniki dedykowane. |
| ROCCAT / Turtle Beach | RocNGine | `rocngine.exe` | [Myszy, klawiatury, podkładki i słuchawki](docs/review-roccat.md) |
| Wooting | WootNGine | `wootngine.exe` | [Światła pod każdym klawiszem, profile i przełączniki magnetyczne](docs/review-wooting.md) |
| QMK / VIA / Vial / Keychron / Glorious i inne | QmkNGine | `qmkngine.exe` | [Światła i klawisze otwartych klawiatur](docs/review-via.md) · [Wybrane klawiatury z oprogramowaniem producenta](docs/keyboard-controls.md) |
| Endorfy / SPC Gear | EndoNGine | `endongine.exe` | [Klawiatury, myszy i mikrofon](docs/review-endorfy.md) |
| Lamzu / Pulsar / Endgame Gear / Glorious / VXE / Zaopin i inne | AimNGine | `aimngine.exe` | [Myszy z własną pamięcią](docs/review-aim.md) · [Bateria słuchawek, klawiatur i myszy](docs/review-aim.md#battery-only-devices) · [Wszystkie marki](checked.md#aimngine-multi-brand) |
| PlayStation / Xbox / Nintendo Switch / Steam i inne kontrolery do gier | PadNGine | `padngine.exe` | [Bateria, test i przypisania przycisków, profile, światła, triggery i kalibracja gałek](docs/review-pads.md) |
| Philips Hue / Govee / Nanoleaf / WLED / E1.31 | LumiNGine | `lumingine.exe` | [Światła w sieci domowej](docs/review-network.md) |

Każda marka ma taką samą stronę ustawień. **Zapisz w urządzeniu** zapisuje je w pamięci sprzętu, więc działają na innym komputerze i bez NGineHub. Jeśli urządzenie nie potrafi czegoś zapamiętać, przycisk nazywa się **Zastosuj**. Zobacz, [co działa, a co trzeba jeszcze sprawdzić](checked.md).

Przed zapisem lub przywróceniem ustawień fabrycznych NGineHub próbuje zachować na tym komputerze ustawienia ostatnio odczytane z urządzenia, do pięciu zestawów na urządzenie. Wybierz zestaw z listy **Wcześniejsze ustawienia**, sprawdź, co się zmieni, i zapisz go. Gdy zapis przerwie się w połowie, użyj przycisku **Przywróć poprzednie ustawienia** w komunikacie o błędzie. Propozycja zostaje także po ponownym podłączeniu urządzenia i po ponownym uruchomieniu programu. NGineHub nie ma wtedy pewności, że to ten sam egzemplarz, więc prosi o sprawdzenie i tylko wczytuje wcześniejsze ustawienia, żeby można było je przejrzeć i zapisać. Tak samo jest, gdy urządzenie bezprzewodowe przestało odpowiadać albo jego odbiornik nie podaje modelu. Nie da się przywrócić wartości, których urządzenie nigdy nie podało, a zestaw dotyczy tego profilu w urządzeniu, z którego pochodzi.

Jeśli nie uda się zachować punktu przywracania, program wstrzyma zapis do urządzenia. Jeśli pojawi się opcja kontynuacji bez kopii, zgoda obejmie jedną próbę. Cofnięcie zmian może być wtedy niemożliwe. Przed przywróceniem zapisz lub odrzuć oczekujące zmiany. Po ponownym podłączeniu sprawdź egzemplarz i aktywny profil.

<details>
<summary><strong>Ikony aplikacji i stan mikrofonu w zasobniku</strong></summary>

![Ikony integracji w zasobniku Windows, w tym mikrofon z czerwonym znacznikiem wyciszenia](docs/images/tray.png)

Każda integracja ma własną ikonę. HyperNGine pokazuje mikrofon, gdy możesz nim sterować. Biały minus na czerwonym tle oznacza wyciszenie, a szara ikona brak połączenia. Podczas ładowania piorun jest ciemny poniżej poziomu baterii i biały powyżej. Najedź na ikonę, aby odczytać dokładny procent, jeśli urządzenie go udostępnia.

![Ikony ładowania w sześciu rozmiarach od pustej do pełnej baterii. Biały piorun ciemnieje na tle wypełnienia.](docs/images/tray-charging.png)

</details>

> **Sprzęt widać na liście, ale diody nie świecą?** Sprawdź **Wymagania** i widoczność urządzenia na zapisanej mapie 2D. Windows może rozpoznać model, nawet gdy jego kontroler LED jest nieobsługiwany. Zobacz [OpenRGB, sterowniki i diagnostykę](docs/rgb.md).

<details>
<summary><strong>Identyczne urządzenia, odbiorniki i praca w tle</strong></summary>

- **Rival 5 #1** i **Rival 5 #2** to pozycje na bieżącej liście. O wyborze profilu decyduje klucz egzemplarza. Gdy urządzenie nie ma numeru seryjnego, zmiana portu USB może zmienić ten klucz. Miejsce na mapie 2D przechodzi wtedy samo. Mysz podłączona naraz kablem i odbiornikiem to jedna pozycja. Dwie takie same myszy pokazują wszystkie połączenia, żeby żadne nie zniknęło. HyperNGine obsługuje jednocześnie jeden mikrofon lub zestaw słuchawkowy danego modelu.
- Lista reaguje na zmiany HID w Windows. **Odśwież** sprawdza też urządzenia za odbiornikiem. Możesz skonfigurować autostart integracji i przygotować pliki OpenRGB bez skanowania kontrolerów.
- Wspólne RGB uruchamia silniki w tle tylko dla podłączonych urządzeń uwzględnionych w układzie. Bez sprzętu HyperX hub pomija HyperNGine.
- Przy wyłączonej synchronizacji hub uruchamia obsługę sprzętu po wejściu do jego panelu. Silniki SteelNGine i LogiNGine mogą działać w tle po zamknięciu panelu. HyperNGine utrzymuje ikonę w zasobniku w tym samym procesie co okno.
- Przed testami zamknij inne aplikacje sterujące tym samym sprzętem. Zachowaj sterownik sprzężenia zwrotnego kierownicy.

</details>

<details>
<summary><strong>Nawigacja i skróty klawiaturowe</strong></summary>

| Skrót | Działanie |
| --- | --- |
| **F5** lub **Ctrl+R** | Odświeża listę urządzeń i bieżący widok. Zachowuje edytowany profil RGB. |
| **Alt+←** lub **Alt+→** | Przechodzi wstecz lub dalej i pamięta wybrany egzemplarz. Działają też przyciski na pasku tytułu i boczne przyciski myszy. |
| **Tab** lub **Shift+Tab** | Przechodzi między kontrolkami. |
| **Strzałki** | Wybierają sąsiednią kontrolkę, regulują suwak lub przesuwają element mapy. **Shift** zwiększa krok. |
| **Enter** lub **Esc** w oknie niezapisanych zmian | **Enter** zatwierdza zaznaczoną opcję. Domyślnie jest to **Zapisz**, jeśli jest dostępne, a w pozostałych przypadkach **Anuluj**. **Esc** anuluje. |

</details>

## Makra

### Skróty dla dowolnej klawiatury

1. Otwórz **Makra → Ogólne**. W **Sekwencjach** nagraj serię klawiszy, kliknięć i przerw. W **Komendach** możesz też dodać tekst z opcjonalnym Enterem lub uruchomienie zaufanego lokalnego pliku EXE z argumentami. Argumenty ze spacjami umieść w cudzysłowie.
2. W **Skrótach** wybierz akcję i kliknij **Nagraj skrót**. Naciśnij **Alt+3**, wybierz **Dodaj skrót** i kliknij **Zastosuj**. Pierwsze przypisanie włącza skróty ogólne w Windows. W innej aplikacji naciśnij i puść tę kombinację, żeby wykonać akcję. **F12** zatrzymuje sekwencję.
3. Wybierz **Dodaj grę** i wskaż jej plik lub wpisz jego nazwę, np. `game.exe`. Przypisz do tego samego skrótu inną akcję. Gdy gra jest na pierwszym planie, zastępuje tylko pokrywające się skróty. Do zapisanych przypisań wrócisz przez **Profile gier**.

W Windows pozostaw NGineHub uruchomiony. Skróty są wstrzymane podczas edycji w Hubie. Nie wpisuj haseł w komendach. Hub zapisuje akcje lokalnie jawnym tekstem, osobno od profili urządzeń. Na Linuksie możesz je edytować i zapisywać.

### Makra urządzeń

W menu po lewej wybierz **Makra**, mysz lub klawiaturę i profil. Kliknij **Nowe makro**, rozpocznij nagrywanie i w zaznaczonym polu użyj klawiszy, przycisków myszy lub rolki. **Esc** albo zmiana okna kończy nagranie. **Podgląd** pokazuje kroki bez ich wykonywania. Przytrzymania, zwolnienia i przerwy możesz też dodać ręcznie.

W Windows wybierz makro w ustawieniach przycisków urządzenia, włącz przypisania i kliknij **Zastosuj**. Wspólny profil działa na komputerze, gdy jest uruchomiony NGineHub lub integracja. Makra nie trafiają do pamięci urządzenia. Aby edytować dotychczasowe przypisania LogiNGine (także dla kierownic) lub skróty SteelNGine, w dziale **Makra** wybierz nazwę integracji. Obie korzystają z tego samego edytora i zachowują własne pliki ustawień. Na Linuksie możesz te profile edytować i eksportować do pliku.

## Strefy i wyjścia RGB

W **Ustawieniach → Strefy i wyjścia RGB** wybierz urządzenie i port. Ustaw długość łańcucha, liczbę aktywnych diod, kierunek i kolejność kolorów. Na porcie o stałej długości pozostałe diody gasną, a następny kanał zachowuje swoją pozycję. Zobacz [ustawienia ARGB](docs/argb-outputs.md) i [dobór sterownika](docs/rgb-ownership.md).

W panelu urządzenia kliknij miniaturę obok nazwy, żeby powiększyć podgląd. W Windows [pierwsza K55 RGB](docs/review-corsair.md#live-colors) ma trzy strefy. Kliknięcie klawisza zmienia kolor całej jego strefy.

Przełącznikiem obok portu możesz wyłączyć nieużywaną strefę. Wyłączona strefa znika z rysunku i gaśnie w efektach lokalnych oraz we Wspólnym RGB. Po ponownym włączeniu zachowuje numer kanału i pomalowane kolory. **Przywróć domyślne strefy** resetuje przełączniki dla wybranego urządzenia. Efektami w pamięci urządzenia steruje samo urządzenie.

Dla urządzenia wybierz RGB, RBG, GRB, GBR, BRG lub BGR. Każda strefa może dziedziczyć kolejność z urządzenia lub mieć własną. Dwa egzemplarze tego samego modelu mają osobne ustawienia. Wyjścia OpenRGB pojawiają się po połączeniu z kontrolerem. W pozostałych integracjach otwórz raz panel urządzenia, żeby wczytać strefy.

Przy regulowanych wyjściach ARGB wpisz liczbę diod obok każdego złącza i kliknij **Zapisz w hubie**. Przy złączach cyfrowych obsługiwanych przez OpenRGB przycisk nazywa się **Zastosuj długości**. Dla pustego złącza wpisz zero, jeśli kontroler na to pozwala. Stałe długości i automatyczne pomiary są tylko do odczytu. Razer Chroma Addressable RGB Controller obsługuje do 80 diod na kanał i 240 łącznie.

<a id="wspólne-rgb"></a>

## Studio RGB

Otwórz **Efekty**, żeby wypróbować podświetlenie na podglądzie biurka. Komunikat pod nagłówkiem **Studio RGB** informuje, czy zmiany widać tylko w podglądzie, czy od razu trafiają na sprzęt. Studio zapisuje zmiany automatycznie po krótkiej przerwie. W zakładce **Układ 2D** rozmieścisz urządzenia, a w zakładce **Urządzenia** sprawdzisz, które uczestniczą w synchronizacji.

W **Studio RGB → Profile i grupy** utwórz grupę, np. „Biurko”, i dodaj do niej urządzenia. Pod nagłówkiem **W profilach** zaznacz profile, które mają z niej korzystać. Nazwy profili i grup możesz zmienić. Profil przechowuje efekt, tło, trasę i układ 2D. Bez wybranej grupy w synchronizacji uczestniczy cały widoczny układ.

**Dwa efekty jednocześnie.** W profilu A zaznacz „Biurko” i „Komputer”. Na liście **Edytujesz** wybierz „Biurko” i ustaw falę. Następnie wybierz „Komputer” i ustaw stały kolor. Skład grup jest wspólny dla profili, a ich efekty zapisują się osobno w każdym profilu. **Użyj efektu profilu** przywraca dziedziczenie. Obraz, przechwytywanie ekranu i skrypty są dostępne dla efektu profilu.

Jeśli urządzenie jest w kilku wybranych grupach, pierwszeństwo ma pierwsza na liście grupa z własnym efektem. Przy urządzeniu zobaczysz jej nazwę. **Przenieś grupę na początek** zmienia kolejność we wszystkich profilach. Przy aktualizacji zamknij też osobne silniki i wymień cały pakiet. Starsze silniki mogą nie odczytać układu z efektami grup.

W zakładce **Podświetlenie** urządzenia wybierz **Włącz malowanie** albo włącz efekt. Wybierz kolor i kliknij świecące miejsce lub jego podpis. Przeciągaj pędzlem po klawiszach lub pojedynczych diodach taśmy. **Całe urządzenie** wypełnia widoczne strefy. Gumka przywraca efekt pod kolorem. **Cofnij** lub **Ctrl+Z** cofa ostatnie pociągnięcie. Wybierz **Zmień nazwę strefy**, żeby podpisać złącze. Na rozpoznanej wersji RTX 3060 Ti **Pasek** odpowiada kanałowi 5.

**Profile gier** to osobna zakładka. Pokazuje przypisania w programie oraz ostatni odczyt pamięci obsługiwanych urządzeń. Grupuj wpisy według gry lub urządzenia. Żeby odświeżyć odczyt albo zmienić ustawienia, otwórz odpowiedni panel z listy.

**Wyślij falę od klawiatury do myszy innej marki.** Potrzebujesz dwóch zgodnych urządzeń ze sterowanym podświetleniem.

1. W **Studio RGB → Układ 2D** przeciągnij urządzenia na właściwe miejsca. Lista pokazuje rozpoznany sprzęt pod jego nazwami. **−** wyłącza urządzenie ze wspólnego RGB, a **+** przywraca.
2. Przy wyłączonym wspólnym RGB przejdź do **Studio RGB → Efekty → Po naciśnięciu → Fala od kliknięcia**. Użyj **Test W** lub **Test myszy**, żeby zobaczyć impuls w podglądzie. Po włączeniu wspólnego RGB i zapisaniu zmian przyciski wysyłają impuls również na urządzenia.
3. Pod ustawieniami efektu rozwiń **Efekt na mapie 2D**, włącz **Wyznacz trasę** i przesuń **Cel** na mysz. Dopasuj szerokość trasy i siłę efektu. Przy efekcie ciągłym możesz też wybrać **Początek**.
4. Wybierz **Włącz wspólne RGB** i naciśnij **W**. Od teraz każda zmiana od razu trafia na urządzenia, a strzałka obok przycisku ją cofa. **Wyłącz wspólne RGB** przywraca lokalne profile programowe. Kontroler PC może zachować ostatnią klatkę.

![Galeria efektów w Studio RGB z wyszukiwarką i filtrami kategorii po lewej oraz podglądem biurka i ustawieniami jasności, tempa i kierunku po prawej](docs/images/rgb-pl.png)

W galerii znajdziesz **61 efektów** w grupach **Spokojne**, **W ruchu**, **Po naciśnięciu**, **Do muzyki** oraz **Obraz i gra**. Miniatury pokazują efekty w ruchu. Efekt znajdziesz po nazwie, ulubione oznaczysz gwiazdką, a **Losuj** wybierze za Ciebie. Możesz zachować barwy wzoru, wybrać dwa kolory lub rozciągnąć gradient wzdłuż trasy. Po rozwinięciu **Tła** ustaw na przykład jednolity kolor, przypływ albo zorzę polarną. **Siła efektu** określa, jak mocno efekt odcina się od tła. **Jasność** zmienia obie warstwy.

**Studio RGB → Efekty → Obraz i gra → Obraz** odwzorowuje plik PNG, JPEG, BMP lub GIF na całej mapie. Hub zachowuje lokalnie pomniejszone klatki 64 × 36. Przezroczyste miejsca odsłaniają warstwę **Tło**. Tryb **Dwa kolory** przypisuje barwy według jasności pikseli, a **Gradient** rozciąga je przestrzennie.

**Kolory ekranu** pobierają obraz z głównego monitora przy włączonym wspólnym RGB. Kolory pulpitu mogą być widoczne na urządzeniach. Aktywny profil wraca przy następnym starcie. Wybierz inny efekt lub wyłącz wspólne RGB, żeby zakończyć odczyt. [Podgląd obrazu na klawiaturze i dwóch myszach](docs/images/image-pl.png) · [Format plików i ograniczenia](docs/rgb.md#image)

**Własny efekt** napiszesz w zwykłym pliku tekstowym. Zapis w Notatniku od razu odświeża efekt. [Opis i sześć przykładów](sdk/rgb-effect/README.md).

Ustawiony wygląd zachowasz pod nazwą w **Zapisanych wyglądach** pod ustawieniami efektu. Włączysz go jednym kliknięciem, regułą powiadomień albo z innego programu.

<details>
<summary><strong>Edytor stanowiska 2D, proporcje i przywracanie układu</strong></summary>

Otwórz **Studio RGB → Układ 2D** albo uruchom `nginehub.exe --layout`. W samodzielnym oknie marki **Studio RGB** jest na pasku tytułu.

- Wybierz urządzenie z listy po lewej, żeby pod mapą zobaczyć jego położenie i wymiary. Każdą z kilku myszy lub listew LED ustawisz osobno, a fala uwzględni jej pozycję. Przycisk **−** wyłącza urządzenie ze wspólnego RGB. Nadal możesz otworzyć jego panel.
- Przeciągnij element lub przesuń go strzałkami. **Shift** zwiększa krok. Pomarańczowy uchwyt w prawym dolnym rogu zmienia rozmiar. Klawiaturę, podkładkę, monitor, obudowę i listwę rozciągniesz z klawiszem **Shift** osobno na szerokość i wysokość. Inne urządzenia zachowują kształt. **Rzeczywisty rozmiar** przywraca wymiary przyjęte dla danego typu sprzętu. Przesunięcie obudowy przesuwa także te widoczne podzespoły, których środki znajdują się w jej obrębie.
- Kliknij **Podgląd fali**, aby zobaczyć przebieg od W przy bieżących pozycjach bez sterowania sprzętem. Po kliknięciu elementu na mapie wystarczy spacja. **Ctrl+Z** cofa do 32 zmian, także **Domyślny układ**, a **Ctrl+Y** je ponawia.
- **Esc** wraca do **Efektów**. Zmiany zapisują się same, a program pyta o nie tylko wtedy, gdy zapis się nie udał.
- Wspólny plik `%LOCALAPPDATA%\NGineHub\layout.json` ma wersjonowany format. Aplikacja zapisuje go przez atomową podmianę. Jeśli drugie okno zmieniło układ, **Odśwież** wczyta nową wersję.

Edytor pokazuje współrzędne środka i wymiary w centymetrach. Przelicznik wynosi 1,905 cm na jednostkę siatki. Monitor z podstawą ma około 57 × 41 cm, a pełna klawiatura 42 × 14 cm. Obudowę widać z boku. Jako punkt odniesienia dla podzespołów posłużyły [płyta ATX Gigabyte](https://www.gigabyte.com/Motherboard/B550-GAMING-X-V2-rev-10-11-12/sp) i [karta Gainward z trzema wentylatorami](https://www.gainward.com/main/vgapro.php?id=1233&lang=en). Wymiary są przykładowe. Aktualizacja zachowuje pozycje oraz rozmiary, które sam zmieniłeś.

[Model](core/runtime/src/layout.rs) operuje na powierzchni 64 × 36 w jednostkach szerokości klawisza. Współrzędne X i Y określają środek elementu. [Edytor](core/ui/src/studio.rs) i [rysowanie urządzeń](core/ui/src/studio/figures.rs) należą do wspólnego interfejsu. Integracje używają `Layout::point` dla współrzędnych względnych oraz `Layout::strip` dla jednowymiarowej strefy. Silniki wczytują zmiany podczas synchronizacji i sprawdzają plik najwyżej raz na sekundę. Widoczność ilustracji na mapie sama w sobie nie oznacza obsługi sterownika.

</details>

<details>
<summary><strong>Kliknięcia myszy, kolory i strefy</strong></summary>

W **Po naciśnięciu** wybierz **Fala od kliknięcia**. Naciśnięcie klawisza wysyła falę od tego klawisza. Lewy, prawy i środkowy przycisk myszy oraz X1 i X2 wysyłają falę od miejsca przycisku na mapie. Mysz może być źródłem także bez klawiatury. [Raw Input](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerrawinputdevices) pozwala skojarzyć kliknięcie z konkretnym urządzeniem USB. Jeśli inna część programu już korzysta z rejestracji myszy, odczyt stanu przycisków działa jedynie ze wspólną pozycją myszy. Jeśli kilka myszy za jednym odbiornikiem zgłasza ten sam identyfikator, hub pomija niejednoznaczne kliknięcie. Naciśnięcia i ruchy nie są zapisywane na dysku.

**Dwa kolory** zmieniają się w czasie, a przy świetle stałym dzielą obszar na połowy. **Gradient** układa kolory wzdłuż wybranej osi lub trasy. Tło ma własne tempo i jasność. Widać je też poza wyznaczonym pasem. Wybierz jednolitą czerń, aby efekt wygasał do czerni. W panelach urządzeń możesz ustawić osobne tła lokalne.

[Profil](core/runtime/src/desk/sync.rs) w `%LOCALAPPDATA%\NGineHub\desk.json` jest wspólny dla uruchomionych integracji. Profile i grupy są w pliku `rgb-studio.json` w tym samym katalogu. Hub przywraca włączony profil przy starcie. SteelNGine i HyperNGine obsługują zgodne urządzenia, w tym strefy jednokolorowe z regulacją jasności. Mikrofon może pozostać ciemny przy wyciszeniu. LogiNGine uruchamia osobno obsługę oświetlenia strefowego zgodnych urządzeń HID++. Włączenie RGB nie uruchamia obsługi kierownicy. Dostępność integracji nie gwarantuje obecności sprzętu ani reakcji diod. Przy przywracaniu trybu fabrycznego część myszy i podkładek wymaga odłączenia i ponownego podłączenia.

</details>

<details>
<summary><strong>Muzyka i zdarzenia z gier</strong></summary>

Dla efektów **Do muzyki** wybierz wyjście lub wejście Windows w **Ustawienia → Ogólne → Źródło dźwięku dla RGB** albo w **Studiu RGB**, gdy zaznaczony jest efekt muzyczny. Domyślne jest systemowe wyjście multimedialne. Wspólny [miernik](core/runtime/src/audio.rs) odczytuje poziom sygnału podczas działania efektu, bez nagrywania próbek i bez przełączania urządzeń Windows.

Na Windows wybierz **Obraz i gra → Gra** i włącz wspólne RGB. Zostaw **Wszystkie gry → Automatycznie → Kolory z gry**. Jedno ustawienie obejmuje gry korzystające z obsługiwanych wejść GameSense, Chroma i LIGHTSYNC. Aktywna gra ma pierwszeństwo. Wykryty tytuł możesz też przypiąć jako filtr. W profilu lub grupie ustaw pasek poziomu, pulsowanie poniżej wybranego progu, kolory z gry albo błysk przy eliminacji, śmierci, asyście lub dowolnej rozpoznanej akcji. Serwer NGine działa lokalnie w procesie SteelNGine, również bez urządzeń SteelSeries. Nowe przypisanie domyślnie uruchamia wszystkie wejścia. Możesz ograniczyć je do wybranego źródła.

- **Wszystkie gry** działa bez listy tytułów i skryptów dla poszczególnych gier. Jeśli gra przesyła tylko poziom, pojawia się pasek. Pierwszeństwo ma obraz z dowolnego włączonego SDK. Dane meczu z Riot są dodatkowym źródłem dla League of Legends, gdy wybierzesz ten tytuł ze źródłem **Automatycznie** lub **NGine** albo włączysz automatyczne klipy dla tej gry.
- **GameSense** pozostaje przypisany do starszych profili. Zamknij SteelSeries GG przed uruchomieniem [zgodnej gry](https://github.com/SteelSeries/gamesense-sdk/blob/master/doc/api/sending-game-events.md). Odbiornik udostępnia adres w `coreProps.json` i przywraca poprzedni plik, jeśli nadal jest właścicielem wpisu. NGine renderuje kolory, strefy, klawisze i bitmapy. Pasek preferuje zdrowie gracza, potem ostatni dostępny wskaźnik. Domyślna skala wynosi 0–100.
- Włącz **Automatycznie → Kolory z gry** przed uruchomieniem gry. **Razer Chroma** obsługuje lokalne HTTP (54235), HTTPS (54236) i WSS (13339). Część gier łączy się przez TLS z `chromasdk.io`, a publiczny DNS kieruje tę nazwę na Twój komputer. Dla nich włącz **Gry Chroma bez Synapse** pod **Źródłem danych z gry** i potwierdź pytanie Windows. W pakiecie SDK jest też [biblioteka NGine](sdk/game-rgb/native/README.md) dla aplikacji z opcją wyboru dostawcy. Gry wczytujące bibliotekę podpisaną przez Razera nie są obsługiwane tą drogą. [Konfiguracja bez Synapse](sdk/game-rgb/README.md#local-chroma-without-synapse).
- **LIGHTSYNC (LGS)** działa bez G HUB. Gry z własnym klientem potoku LGS łączą się bezpośrednio. Jeśli gra szuka dostawcy LED SDK w Windows, zamknij gry, ustaw **Źródło danych z gry** na **Automatycznie** lub **LIGHTSYNC (LGS)** i włącz **Gry LIGHTSYNC bez G HUB**. Potwierdź zmianę jako administrator. Wersja instalowana i przenośna zawierają [biblioteki dla gier 32- i 64-bitowych](sdk/game-rgb/logitech/README.md). Przełącznik działa dla wszystkich użytkowników. NGine zapamiętuje standardowe wpisy G HUB osobno dla obu architektur. Przy wyłączaniu przywraca je tam, gdzie nadal jest zarejestrowany jako dostawca. Nierozpoznany dostawca blokuje włączenie. Jeśli G HUB zajmuje kanał LGS, zamknij G HUB i uruchom grę ponownie.
- **NGine** rozpoznaje proces gry i utrzymuje jeden obraz. Przy zakończeniu wybranego strumienia może użyć drugiego. [Wspólny serwer](core/runtime/src/game/router.rs) nadaje ID każdej rozpoznanej akcji. Przykładowo krok licznika `PLAYER_KILLS` w GameSense uruchamia jeden błysk, nawet gdy dwa inne SDK odświeżają kolory. Sam kolor nie oznacza eliminacji. [Opis protokołów i ograniczeń](sdk/game-rgb/README.md#existing-games).
- Rozwiń **Diagnostyka gry**, żeby sprawdzić cztery ostatnie zgłoszenia akcji, ich źródła i ID. Panel osobno liczy nowe zdarzenia, duplikaty, pominięcia ze źródeł zapasowych i błędy. Ostatni czas, mediana (p50) i 95. percentyl (p95) dotyczą obsługi paczek w NGine. Pomiar nie obejmuje transmisji ani reakcji diod.

Po wygaśnięciu danych pojawia się tło efektu. Wyłączenie wspólnego RGB przywraca lokalne podświetlenie.

</details>

<details>
<summary><strong>Podświetlenie Razer, GIGABYTE i Gainward</strong></summary>

Wersje na Windows i Linuksa zawierają **OpenRGB 1.1 (8e16de2)**. Wypakuj całą paczkę. NGineHub sprawdza pliki przed uruchomieniem prywatnego serwera. Jeśli inny OpenRGB już działa, zamknij go i zwolnij port 6742. Sterowanie wróci automatycznie. [Instrukcja i procedura zmiany wersji](docs/rgb.md)

Każdy kontroler ma tę samą stronę co klawiatura SteelSeries: rysunek, wspólny katalog efektów, malowanie i podgląd na żywo. Przełącznik **Studio RGB → Urządzenia → Dołącz podzespoły PC** decyduje, czy płyta, GPU i RAM biorą udział we wspólnym efekcie.

Rozpoznanie płyty głównej i odczyty karty graficznej działają też bez RGB. Jeśli karta Gainward z podmienionym VBIOS przedstawia się jako Palit, możesz zmienić jej nazwę w programie. Odczyt i polecenia dla sprzętu się nie zmieniają. [Opis działania, sterowniki i ograniczenia](docs/rgb.md) zawiera też informacje o opcjonalnym PawnIO. Sam odczyt nazwy modelu nie potwierdza obsługi jego diod.

</details>

## momentsNgine i klipy z gier

Na Windows otwórz **Narzędzia → Klipy → Gry → Dodaj grę**. Wybierz uruchomione okno i zapisz profil. Opcja **Nagrywaj tę grę** jest domyślnie zaznaczona. Przy następnych uruchomieniach [momentsNgine](moments/src/session.rs) buforuje zatwierdzone okno, gdy jest na pierwszym planie. Przełączenie okna, blokada lub wstrzymanie z zasobnika kończy sesję i czyści bufor po domknięciu oznaczonego fragmentu.

- **Ctrl+Shift+F8** zachowuje domyślnie 30 sekund przed akcją i 10 po niej. Skrót i czasy można zmienić. Bliskie akcje trafiają do jednego filmu z osobnymi znacznikami, do 90 sekund. Granice pliku zależą od klatek kluczowych i dostępnego materiału.
- W **każdej grze** wybierasz te same akcje. Nowy profil ma zaznaczoną eliminację. Możesz włączyć śmierci, asysty i inne zdarzenia `player.*` z identyfikatorem. Wyłącz wszystkie akcje, aby używać wyłącznie skrótu. Zapisane wcześniej wybory pozostają bez zmian.
- Podczas automatycznego nagrywania hub uruchamia lokalne odbiorniki SDK również przy wyłączonym wspólnym RGB. [Serwer](integrations/steel/engine/src/gamesense.rs) rozpoznaje przyrost licznika gracza GameSense, akcje z kluczem przesłane przez zatwierdzony proces i dane z dostępnych czytników meczu. Przy samych kolorach lub braku wiarygodnych danych użyj skrótu.
- W **Klipy → Ustawienia → Powiadomienie w grze** włączysz komunikat na trzy sekundy po zapisaniu pliku. Jest widoczny nad zatwierdzonym oknem gry. Jeśli włączysz również powiadomienia Windows, pojawią się w zastępstwie, gdy nakładka jest niedostępna.
- Dźwięk gry, wybrany mikrofon i aplikację Discord włączysz osobno w profilu gry. Domyślnie wszystkie trzy źródła są wyłączone. **Ctrl+Shift+M** wycisza mikrofon tylko w nagraniu. Discord obejmuje też powiadomienia i dźwięk udostępnianych transmisji. Głos odtwarzany przez grę może pozostać na ścieżce gry.
- Wybierz **Biblioteka → Odtwórz i edytuj**. Spacja przełącza odtwarzanie i pauzę. Ustaw początek klawiszem **I**, koniec klawiszem **O**. Dostosuj głośność albo wycisz wybrane źródła i kliknij **Zapisz kopię**.
- **Do udostępnienia wybierz kopię.** Zawiera wybrany fragment i jeden miks lub sam obraz po wyciszeniu wszystkiego. Oryginał zachowuje miks i osobne ścieżki AAC wszystkich nagranych źródeł. W starszych klipach z jedną ścieżką można regulować tylko cały miks.
- Zmiana samego dźwięku zachowuje zakodowany obraz H.264. Przycięcie uruchamia ponowne kodowanie wybranego fragmentu. Rozpoczęty eksport może dokończyć się po zamknięciu huba.
- W **Klipy → Gry** sprawdzisz tempo nagrywania, opóźnienie kodera, kolejkę i zajętość bufora. Gdy obraz pozostaje nieruchomy, rejestrator może powtarzać klatki. Licznik pominiętych klatek pokazuje straty osobno. Po wykryciu przeciążenia możesz wypróbować 720p30. Zapisz profil, aby zastosować zmianę.
- W **Bibliotece** otworzysz plik w domyślnym odtwarzaczu, przypniesz go lub usuniesz po potwierdzeniu. Limit początkowy wynosi 10 GiB. Usuwanie najstarszych nieprzypiętych klipów wymaga włączenia w ustawieniach.

## Nakładka i monitorowanie w grze

W Windows otwórz **Narzędzia → Nakładka**, włącz nakładkę, a na karcie **Gry** dodaj okno lub plik EXE. Kliknij **Zapisz**. Tylko ta ścieżka włącza zapisany układ automatycznie. Możesz też wywołać nakładkę skrótem w bieżącym oknie do chwili zmiany aplikacji. Nagrywanie, RGB i ekrany urządzeń mają własne ustawienia.

- **Ctrl+Alt+F9** pokazuje lub ukrywa panel. **Ctrl+Alt+F10** przełącza pomiary. W zakładce **Skróty** zmienisz lub wyłączysz każde przypisanie.
- W trybie **Dyskretny** zmiany pojawiają się na trzy sekundy. **Stały pasek** wyświetla baterię i ładowanie, aktywne profile, mikrofon sprzętowy i AudioNGine, ChatMix oraz bufor klipów. **Wydajność** pokazuje wybrane pomiary i wykresy. Możesz łączyć oba panele.
- W **Widżetach** wybierz kolejność, egzemplarz urządzenia i próg ostrzeżenia. Przy kilku mikrofonach wybierz konkretny. Gdy stan jest nieznany, zobaczysz kreskę. Profil pojawia się po potwierdzeniu przez silnik. Komunikat o zapisanym klipie wymaga gotowego pliku w bibliotece.
- W **Widżetach → Obciążenie i pamięć** wybierz **Aktywna gra**, **Cały komputer** lub **Gra i komputer**. W ostatnim trybie zobaczysz obok siebie CPU, GPU, RAM i VRAM. PC obejmuje grę. Gra oznacza proces aktywnego okna bez osobnych procesów pomocniczych. RAM gry to prywatna pamięć fizyczna, a VRAM dotyczy tej samej karty w obu kolumnach. Wybierz **GB** (miliard bajtów) lub **%** dostępnej pojemności. Temperatury dotyczą sprzętu.
- **FPS gry i ekranu** pokazuje klatki aplikacji w kolumnie **Render** i faktycznie wyświetlone klatki, w tym generowane, w kolumnie **Ekran**. Oznaczenie FG pojawia się po wykryciu takich klatek. Rozróżnienie zależy od [danych gry i sterownika](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/README-ConsoleApplication.md). **Present** oznacza wywołania prezentacji bez klasyfikacji. Z samej liczby FPS nie da się ustalić liczby klatek generowanych. Edytor pokazuje dane przykładowe.
- Bieżące FPS obejmują około sekundy. Średnie FPS, czas klatki, P99 oraz 1% i 0,1% low obejmują do 60 s. Low to 1000 podzielone przez średni czas najwolniejszego ułamka klatek w ms. 1% low i P99 wymagają 100 próbek, 0,1% low wymaga 1000. Wykres czasu klatki pokazuje ostatnie 60 odstępów.
- Lokalny CSV przypisany w **Grach** ma pierwszeństwo. Bez CSV hub może uruchomić dołączony PresentMon dla aktywnego PID. Przy braku danych korzysta z RTSS. Gdy pojawi się błąd sesji ETW, sprawdź [uprawnienia do pomiaru](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/README.md#user-access-denied). NGineHub nie dodaje kont do grup systemowych. Pomiar PresentMon można wyłączyć dla każdego układu.
- Na karcie **Gry** wybierz **Edytuj układ**, aby zmienić monitor, róg, margines, skalę, kontrast lub krycie dla jednej gry. Wyłączenie indywidualnego układu przywraca dziedziczenie. Nakładka pozostaje w obszarze gry na wybranym monitorze i przepuszcza wejście. Obsługiwane są okna z ramką i bez niej. W trybie pełnoekranowym na wyłączność system może ukryć nakładkę.

## ScreenNGine i ekrany LCD oraz OLED

![Edytor ekranów z zaznaczonym zegarem na OLED klawiatury Apex 7 TKL, miniaturami stron pod podglądem i ustawieniami położenia oraz rozmiaru po prawej](docs/images/screens-pl.png)

W hubie otwórz **Narzędzia → Ekrany**. Jeśli widzisz komunikat **Nie wykryto ekranu**, podłącz urządzenie z [obsługiwanym wyświetlaczem LCD lub OLED](docs/screen-devices.md). Pojawi się na liście automatycznie. W samodzielnym programie marki przycisk **Ekrany** pojawia się na pasku tytułu po wykryciu wyświetlacza.

1. U góry wybierz wyświetlacz i otwórz **Układ**. W sekcji **Dodaj widżet** wybierz element dla bieżącej strony albo otwórz **Gotowe widoki**, żeby dodać nową stronę. Każdy ekran ma własny projekt z maksymalnie 16 stronami.
2. Przeciągnij widżet, żeby go przesunąć, albo jego róg, żeby zmienić rozmiar. Strzałki przesuwają element o jeden piksel. Kliknij miniaturę pod podglądem, żeby przełączyć stronę.
3. Kliknij **Zastosuj**, aby wyświetlić stronę na urządzeniu. Żeby zakończyć sterowanie, wybierz **Wyświetlanie → Oddaj ekran urządzeniu**. AJAZZ AK820 Pro zapisuje jeden obraz lub GIF. Użyj tam przycisku **Wyślij na ekran**.

Do wyboru masz zegary, kalendarz, fazę księżyca, własny tekst, odtwarzany utwór, widmo dźwięku, stan baterii, wskaźniki procesora, karty graficznej i pamięci, liczbę klatek, animacje, zdjęcia, GIF-y i filmy. W zakładce **Wyświetlanie** ustawisz jasność, obrót, powiadomienia, ochronę OLED i wygaszanie przy bezczynności.

Na obsługiwanych urządzeniach SteelSeries edytor może wczytać dawne strony OLED z zachowaniem oryginału. Zobacz [obsługiwane modele i ograniczenia](docs/screen-devices.md), [formaty plików i źródła danych](docs/screen-renderer.md) oraz [import OLED i dostęp aplikacji](docs/screen-oled.md). Wysyłanie obrazu na sprzęt wymaga obecnie Windows i obsługiwanego interfejsu USB.

W Windows zmiana języka Huba aktualizuje wbudowane napisy w podglądzie oraz na obsługiwanych klawiaturach i stacjach bazowych SteelSeries. Dotyczy to m.in. ChatMix, wskaźników czasu, komunikatów o braku muzyki lub obrazu i ostrzeżenia o niskim poziomie baterii. Jeśli zmienisz podpis ręcznie, pozostanie w Twojej wersji. Tytuły utworów, własne wiadomości i obrazy z OLED SDK zachowują oryginalną treść.

## Audio i ChatMix

Możesz sterować balansem z innego urządzenia niż to, na którym słuchasz. Wybierz [źródło sterowania](docs/chatmix-inputs.md) i opcjonalnie drugi, niezależny kontroler. Klawisze głośności zmieniają balans dopiero po włączeniu tej funkcji. [Odzyskiwanie głośności](docs/audio-restore.md) uwzględnia późniejsze ręczne zmiany.

W Windows otwórz **Narzędzia → Audio** w NGineHub lub uruchom `audiongine.exe` i włącz **Moduł audio**. Mikser, obróbka mikrofonu, korektor, profile i skróty audio działają w procesie `audiongine-engine.exe`. Po nowej instalacji moduł jest wyłączony. Przy pierwszym uruchomieniu przenosi ustawienia audio z `steelngine.json` do `audiongine.json` obok programu. Hub wznawia pracę modułu tylko wtedy, gdy pozostał włączony. Fizyczne pokrętło ChatMix korzysta ze SteelNGine przy zgodnym sprzęcie SteelSeries. Suwak programowy działa niezależnie.

![ChatMix z równym poziomem gry i czatu oraz wybranym wyjściem USB Audio](docs/images/ux/0.5.1/pl-audio.png)

1. W **Audio → Miks** wybierz wyjście Windows, na którym słychać grę i rozmowę. Aplikacje trafiają domyślnie do kanału **Gra**, a znane komunikatory do **Czat**. W razie potrzeby przenieś aplikację. **Brak** przywraca poziom bazowy i zostawia ją poza miksem. Głośność aplikacji zmienisz też w mikserze Windows i w Xbox Game Bar (**Win+G**).
2. Wybierz **Suwak** i przesuń balans w stronę gry lub czatu. **Wyśrodkuj** znosi dodatkowe tłumienie. Regulacja działa niezależnie od marki słuchawek. Aplikacje korzystające z jednej [sesji audio Windows](https://learn.microsoft.com/en-us/windows/win32/coreaudio/audio-sessions) mają wspólną głośność.
3. Wybierz **Pokrętło**, jeśli Twoje słuchawki lub stacja SteelSeries zgłaszają jego położenie.

Zakładki działają z dowolnymi słuchawkami i mikrofonem.

- **Miks** może też ściszać grę, gdy ktoś mówi, i oczyszczać głosy rozmówców przez wirtualny kabel.
- **Korektor** ma osobne krzywe dla Gry, Czatu i mikrofonu. Wybierz gotowy kształt, wklej krzywą z Equalizer APO lub AutoEq albo pobierz ustawienia z Sonara.
- **Mikrofon** na żywo usuwa szum, wycina dudnienie, wyrównuje głośność i ma bramkę. Nagraj próbkę, żeby porównać efekt na własnym głosie. **Czysty głos prosto w mikrofonie** przekazuje go do każdego programu. Włączenie wymaga zgody administratora i na kilka sekund przerywa dźwięk w Windows.
- **Skróty** obejmują mówienie z przytrzymaniem klawisza oraz wyciszanie mikrofonu, Gry i Czatu.

Jeśli sterownik wyjścia ma własny zestaw efektów, opcja **Osobne korektory bez opóźnienia** może być niedostępna. ChatMix nadal działa. Aby korzystać z osobnych korektorów, wybierz inne wyjście w zakładce **Miks** lub użyj dwóch wirtualnych kabli, które wprowadzają niewielkie opóźnienie. W [wiki](https://github.com/matiserv/NGineHub/wiki/Audio-i-ChatMix) znajdziesz też instrukcję przywracania mikrofonu po restarcie usług dźwięku Windows.

Wyłączenie modułu zatrzymuje przetwarzanie i zwalnia skróty audio. Program zachowuje konfigurację i przywraca ustawienia Windows zmienione przez mikser, o ile nie zmieniłeś ich w międzyczasie.

## Baterie i powiadomienia

Pierwszeństwo ma aktualny odczyt sterownika, potem Windows. Ostatni znany wynik jest oznaczony jako nieaktualny. 0% jest prawidłowym odczytem. Odczyt Bluetooth LE można włączyć osobno.

W **Ustawienia → Baterie** możesz:

- włączyć ikony obok zegara, osobną dla każdego urządzenia, jako rysunek baterii albo liczbę,
- pokazać poziom na górnym pasku okna i kliknięciem otwierać stronę urządzenia,
- ułożyć własne reguły powiadomień: niska lub naładowana bateria, początek i koniec ładowania, podłączenie i odłączenie urządzenia oraz zdarzenia z innych programów. Reguła może też zgasić wspólne RGB albo włączyć zapisany wygląd. Gotowe reguły dodasz jednym kliknięciem.

Powiadomienia i ikony działają, dopóki NGineHub jest uruchomiony. Żeby działały także po zamknięciu okna, włącz **Działaj w tle po zamknięciu okna** w **Ustawienia → Ogólne**. Wentylatorami program nie steruje. Na stronie płyty głównej i karty graficznej pokazuje tylko, czy masz [FanControl](https://getfancontrol.com/).

### Przykład reguły dla programu

Po zakończeniu renderowania możesz na chwilę zmienić kolor biurka.

1. W **Studiu RGB** przygotuj efekt i w **Zapisanych wyglądach** zapisz go pod nazwą `Gotowe`.
2. W **Ustawienia → Baterie → Powiadomienia** wybierz **Dodaj własną** i w polu **Kiedy** ustaw **Zdarzenie z innego programu**. Wpisz `render_done`, wybierz wygląd `Gotowe` i czas działania.
3. W **Ustawienia → Programy** włącz lokalne API. Daj wybranemu programowi dostęp **Odczyt i sterowanie**. Jeśli działa na tym samym komputerze, pozostaw dostęp z sieci domowej wyłączony.
4. Wyślij `render_done` przez [klienta w Pythonie](sdk/hub-api/hub.py) lub [`POST /v1/events`](docs/api.md). Reguła zareaguje tylko wtedy, gdy hub działa, a nazwy zdarzeń się zgadzają.

## SDK

[Publiczne SDK sesji v1](sdk/hub-api/README.md) ma osobne uprawnienia do ekranów, ChatMix, RGB, odczytu baterii i listy profili gier. Po skonfigurowaniu API użyj `nginehub.exe --sdk`, aby pracować bez głównego okna. Przykłady w Pythonie pokazują [tekst na OLED](sdk/hub-api/oled_text.py) i [sterowanie ChatMix](sdk/hub-api/chatmix.py).

| Co chcesz zbudować? | Od czego zacząć? | Paczka Windows |
| --- | --- | --- |
| Integracja urządzenia w dowolnym języku | [SDK integracji](sdk/README.md) · [Sample Mouse](sdk/sample-mouse/Provider.cs) i [Sample Light](sdk/sample-light/Provider.cs) w C# | `NGineHub-Integration-SDK.zip` |
| Klawiatura lub mysz na protokole, który hub już zna, albo sam nowy rysunek, bez programowania | [Paczka bez programu](sdk/README.md#device-package) · [Sample Device](sdk/sample-device/integration.json) | `NGineHub-Integration-SDK.zip` |
| Własny efekt świetlny w zwykłym pliku tekstowym | [SDK efektów RGB](sdk/rgb-effect/README.md) · [sześć przykładów](sdk/rgb-effect/examples) | `NGineHub-RGB-Effect-SDK.zip` |
| Pokrętło, skrót lub kontroler USB do ChatMix | [API ChatMix v1](docs/chatmix.md) · [Klient w Pythonie](examples/chatmix.py) | `NGineHub-ChatMix-SDK.zip` |
| Odczyt urządzeń i baterii, zmiana wspólnego RGB i zdarzenia dla reguł ze Stream Decka, Home Assistanta lub skryptu | [Lokalne API v1](docs/api.md) · [Klient w Pythonie](sdk/hub-api/hub.py) | `NGineHub-API-SDK.zip` |
| Tekst, pasek postępu lub rysunek na ekranie OLED SteelSeries | [SDK OLED v1](sdk/oled/README.md) · [Przykład w Pythonie](sdk/oled/demo.py) | `NGineHub-OLED-SDK.zip` |
| Poziom, kolory i zdarzenia gry we wspólnym RGB lub lokalne klatki w SteelNGine | [SDK Game RGB](sdk/game-rgb/README.md) · [Przykład w Pythonie](sdk/game-rgb/demo.py) | `NGineHub-Game-RGB-SDK.zip` |

Przykłady OLED i Game RGB możesz sprawdzić bez sprzętu w Pythonie 3.11 lub nowszym, bez dodatkowych pakietów. Rozpakuj każde archiwum do osobnego folderu i uruchom w nim `python demo.py`, żeby zobaczyć podgląd w terminalu.

- Żeby skorzystać z fizycznego ekranu OLED, otwórz **Narzędzia → Ekrany** i wybierz wyświetlacz. W zakładce **Wyświetlanie** włącz **Treści aplikacji (OLED SDK)** i kliknij **Zastosuj**. Po migracji trzeba ponownie udzielić zgody dla każdego ekranu. Odczytaj jego identyfikator poleceniem `python demo.py --list`.
- Żeby wypróbować Game RGB na urządzeniach, zamknij SteelSeries GG, wybierz **Studio RGB → Efekty → Obraz i gra → Gra → GameSense** i włącz wspólne RGB. Uruchom `python demo.py --send shared`. Przycisk **Wyłącz wspólne RGB** przywraca lokalne podświetlenie.

Game RGB wysyła zdarzenia przez lokalne HTTP. Lokalne API korzysta z HTTP i zdarzeń serwera (SSE). ChatMix, OLED i integracje zewnętrzne z programem wymieniają dane w formacie JSON Lines.

<details>
<summary><strong>Uruchomienie integracji zewnętrznej</strong></summary>

Integracja działa jako osobny proces. Wykrywa sprzęt i obsługuje polecenia. Hub rysuje kontrolki obok wbudowanych urządzeń, a podczas synchronizacji wysyła kolory diod. [Sample Light](sdk/sample-light/Provider.cs) możesz skompilować i przetestować poleceniem `.\sdk\test.ps1` bez budowania huba.

1. Otwórz **Integracje → Integracje zewnętrzne** i kliknij **Otwórz folder integracji**. Skopiuj do niego katalog dostawcy z plikiem `integration.json` oraz `provider.exe`. [Paczka bez programu](sdk/README.md#device-package) nie potrzebuje pliku EXE. Odśwież listę.
2. Przed włączeniem sprawdź źródło programu. Integracja działa z Twoimi uprawnieniami w Windows. Zmiana manifestu, pliku EXE lub rysunków wymaga ponownej zgody.
3. Aby zatrzymać proces, wyłącz integrację i odśwież listę.

</details>

<details>
<summary><strong>Sterowanie ChatMix ze skryptu</strong></summary>

Przy działającym module Audio otwórz PowerShell w katalogu z `ngine-chatmix.exe`. Dodatnie wartości przesuwają balans w stronę czatu, a ujemne w stronę gry.

```powershell
.\ngine-chatmix.exe get
.\ngine-chatmix.exe step 5
.\ngine-chatmix.exe set -25
.\ngine-chatmix.exe center
```

Tryb `stream` utrzymuje połączenie JSON Lines. [Przykład w Pythonie](examples/chatmix.py) pokazuje obsługę żądań i odpowiedzi.

</details>

<details>
<summary><strong>Wbudowana integracja w Rust</strong></summary>

- [Rdzeń](core/runtime/src/lib.rs) zawiera m.in. kolory, geometrię urządzeń, efekty, czas, IPC, obsługę OpenRGB i model OLED. [Renderer OLED](core/oled/src/lib.rs) jest oddzielną biblioteką, dzięki czemu integracje bez wyświetlacza mogą go pominąć.
- [Wspólny interfejs](core/ui/src/host.rs) tworzy okno, obsługuje nawigację, wybór języka i pojedynczą instancję. [Kontrolki](core/ui/src/widgets.rs), ikony, edytor pól, połączenie z silnikiem oraz [panel sprzętu](core/ui/src/hardware.rs) są współdzielone.
- Integracje zawierają katalogi urządzeń, protokoły i funkcje producenta. Windows obsługuje m.in. sterowniki, HID, klawiaturę, zasobnik i audio. Stan portu i ograniczenia znajdziesz w [opisie wersji na Linuksa](docs/linux.md).
- [Rejestr](hub/src/registry.rs) jest statyczny dla wbudowanych integracji. Integracje zewnętrzne działają w osobnych procesach.

**Dodanie integracji do repozytorium**

Najpierw przeczytaj [umowę dla integracji](docs/integrations.md) i [opis architektury UI](docs/ui-architecture.md). Integracja dostarcza dane i składa stronę ze wspólnych komponentów. Nie może zależeć od GPUI ani rysować własnych widoków. Brakujący komponent dodaj do core. Tę zasadę sprawdza `python scripts/check_ui_architecture.py`.

Utwórz bibliotekę Rust w `integrations/<id>`. Dodaj pakiet do workspace oraz do `hub/Cargo.toml`. Biblioteka eksportuje `pub const INTEGRATION: ngine_ui::Integration`. Podaj unikalny identyfikator, metadane, ikonę i kolor.

1. W `devices` wymień obsługiwane kategorie. Funkcja `detect` otrzymuje [HardwareSnapshot](core/runtime/src/adapters.rs) z listą USB, kartami DXGI i identyfikacją płyty. Jedną migawkę współdzielą wszystkie integracje podczas skanowania. Zwróć `DetectedDevice` dla każdego rozpoznanego egzemplarza. Do `instance` wpisz klucz połączenia, do `shared_rgb` informację, czy sprzęt może uczestniczyć w synchronizacji. Obsługiwane modele podaj w `catalogue`.
2. [API HID](core/runtime/src/hid.rs) udostępnia ścieżki, kolekcje, zdarzenia podłączania i odłączania, otwieranie połączenia oraz wysyłanie raportów. `usb_instance_for_hid` przechodzi od interfejsu do fizycznego rodzica USB przez [drzewo urządzeń Windows](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_parent). Identyfikator wywodzi się z [identyfikatora instancji](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/device-instance-ids). Do profilu trafia skrót. Integracja dobiera kolekcję, implementuje protokół i dekoduje odpowiedzi. Przy rozłączeniu unieważnij kolejkę poleceń powiązaną z danym połączeniem.
3. Funkcja `mount` zwraca `PanelView`. Otwórz wspólną stronę przez `device_panel::mount`, `mount_with` lub `mount_from` i podaj urządzenia, `Connection`, światła oraz wpisy `Editor`. Pole `settings` dodaje ustawienia wspólne dla marki. Pole `startup` opisuje wpis autostartu, a `background` uruchamia obsługę w procesie huba. Operacje sprzętowe wykonuj poza wątkiem interfejsu. Przy osobnym silniku użyj [wspólnego połączenia](core/ui/src/link.rs).
4. W `rgb` wybierz silnik, obsługę osadzoną albo kontroler OpenRGB. Przed pobraniem klatki sprawdź udział urządzenia przez `SyncClock::frame_if` i `Layout::includes`. Jeśli jedna klatka obsługuje więcej urządzeń, sprawdzaj widoczność każdego przed wysłaniem. Korzystaj z `SyncFrame::instance_color` lub `SyncFrame::instance_point` z tym samym kluczem co w `detect`, aby zachować pozycję urządzenia na mapie.
5. Domyślnie ustaw `game_events: false`. SteelNGine przekazuje stan źródeł gry przez `ngine_core::game::publish_live`. Starsza funkcja `publish` udostępnia poziom 0–1 z krótkim czasem ważności lub sygnał braku danych. Odbiorcy korzystają z `SyncFrame` tak jak przy innych efektach. Obsługa protokołu gry pozostaje w integracji.

Najmniejszym przykładem jest [GigaNGine](integrations/gigabyte/src/lib.rs). Wariant z własnym silnikiem i dodatkowymi zakładkami pokazuje [SteelNGine](integrations/steel/panel/src/lib.rs). Dodaj wpis do `INTEGRATIONS` w hubie oraz nazwę pliku do skryptu pakowania i NSIS. Własne okno marki to `launchers/src/bin/<nazwa>.rs` oraz identyfikator z nazwą w [launchers/build.rs](launchers/build.rs). Na przykład `nubingine.rs` otwiera identyfikator `nubi`. Ten mały program, około 0,5 MB, uruchamia `nginehub.exe --only <id>`, więc interfejs jest zainstalowany tylko raz.

**Tłumaczenia**

[Polski, angielski, niemiecki i francuski](core/runtime/i18n) mają osobne katalogi JSON o wspólnych kluczach. Korzystaj z `ngine_core::t!("hub.title")` lub `ngine_core::t!("hub.update.available", wersja)`. Kompilator sprawdza klucze i formaty. Test porównuje słowniki. `i18n::label` służy wyłącznie do tłumaczenia stałych etykiet w starszych tabelach. Identyfikatory protokołu, dane użytkownika i nazwy modeli pozostają bez zmian.

Domyślnie program używa polskiego. Wybór języka jest zapisywany w `%LOCALAPPDATA%\NGineHub\language.txt`. Osobne procesy, ikony zasobnika oraz odczytane wcześniej opisy mogą wymagać ponownego uruchomienia lub odświeżenia.

</details>

## Budowanie i testy

Na Linuksie [zainstaluj biblioteki systemowe i zbuduj pakiet huba](docs/linux.md#build-and-run). Pełny workspace zawiera także komponenty dostępne tylko w Windows.

W Windows wymagane są Rust stable MSVC x64, Visual Studio Build Tools z narzędziami **C++ dla x86 i x64** oraz Windows SDK. Hub zawiera biblioteki LIGHTSYNC dla obu architektur klientów. Do wydania potrzebne są też Python 3.11+, PowerShell oraz NSIS 3 z `makensis.exe`. Uruchom poniższe polecenia z katalogu głównego repozytorium.

```powershell
cargo fmt --all -- --check
python -B scripts/check_ui_architecture.py
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python -B -m unittest discover -s examples
python -B -m unittest discover -s scripts
python -B -m unittest discover -s sdk/hub-api
python -B -m unittest discover -s sdk/oled
python -B -m unittest discover -s sdk/game-rgb
cargo test --workspace --locked --lib python_demo_server -- --ignored
.\scripts\test-languages.ps1
.\scripts\build-windows.ps1
```

`build-windows.ps1` buduje workspace trzy razy, żeby utrwalić sumy kontrolne składników audio, a potem zapisuje paczki w `dist`. Przy pierwszym uruchomieniu pobiera OpenRGB, a `-Offline` korzysta z zapisanej kopii. `-SkipBuild` tylko pakuje ponownie wynik wcześniejszego pełnego uruchomienia.

Do codziennej pracy wystarczy `cargo build --workspace --release --locked`. Buduj cały workspace, żeby aplikacja znalazła silniki i biblioteki obok swojego pliku EXE. Taka wersja nie zainstaluje systemowego efektu audio. Testy oznaczone `ignore` obejmują m.in. oddzielnie dostarczane próbki i komponenty. Uruchamiaj je pojedynczo zgodnie z opisem. Weryfikacja identyfikatorów i pakietów nie zastępuje testu danego modelu oraz wersji firmware.

<details>
<summary><strong>Jak odtworzyć podgląd ze zrzutów i przygotować wydanie</strong></summary>

Uruchom [przykład podglądu](hub/examples/preview.rs) z katalogu głównego repozytorium. Program używa tymczasowego profilu i symulowanych urządzeń. Na przykładowym biurku w Windows zobaczysz sprzęt SteelSeries, a na Linuksie urządzenia Razer.

```powershell
cargo run --locked -p nginehub --example preview -- --layout --desk-demo --pc --pl
```

W układzie 2D ukryj jedną z dwóch myszy i naciśnij **F5**. We wspólnym RGB powinna uczestniczyć tylko widoczna mysz. Aby zobaczyć inne widoki, zamień argumenty po osobnym `--` w powyższym poleceniu.

| Widok | Argumenty podglądu |
| --- | --- |
| Dashboard z odczytami | `--dashboard-data --pl` |
| Efekty w Studio RGB | `--rgb --desk-demo --pl` |
| Efekt z obrazu | `--rgb --desk-demo --image-demo --pl` |
| Edytor OLED w Windows | `--panels --screens --pl` |
| DPI, odpytywanie i przyciski myszy | `--device --mouse --pl` |
| Reakcja klawiszy Wooting | `--device --wooting --pl --desk-demo` |
| Analogowe osie Xbox | `--profiles --keyboard --axes --pl` |

Żeby sprawdzić tłumaczenia, zamień `--pl` na `--en`, `--de` lub `--fr`.

[Proces wydawniczy](.github/workflows/windows.yml) testuje wersję dla Windows, a dla tagów wydania uruchamia również [budowanie dla Linuksa](.github/workflows/linux.yml). Nowy tag `vX.Y.Z` w `matiserv/NGineHub` zgodny z wersją workspace uruchamia publikację instalatora i wersji przenośnej dla Windows, archiwów linuksowych, paczek SDK i `SHA256SUMS.txt` wraz z poświadczeniami GitHub. Wydanie wymaga też pliku `docs/releases/vX.Y.Z.md` z `# NGineHub vX.Y.Z` w pierwszym wierszu. Kompilacje gałęzi trafiają tylko do artefaktów zadania.

</details>

## Zgłaszanie błędów

1. Powtórz problem i otwórz **Ustawienia → O programie → Raport o problemie**. Wybierz urządzenie i opisz, co się stało.
   Jeśli brakuje ustawienia lub działa ono inaczej w programie producenta, możesz [nagrać pojedyncze zmiany](docs/diagnostics.md#record-from-the-problem-report). Podczas nagrywania klawiatury unikaj pisania na niej.
2. Przeczytaj podgląd raportu i kliknij **Kopiuj skrót**. Wklej go do [formularza zgłoszenia](https://github.com/matiserv/NGineHub/issues/new?template=app_report.yml).
3. Jeśli chcesz dołączyć plik, sprawdź cały podgląd i kliknij **Zapisz raport**. Rozmowa z urządzeniem i nagranie USB są oddzielne. Po wyłączeniu rozmowy nagranie pozostaje w pliku. W razie wątpliwości wyślij tylko sprawdzony skrót.

Jeśli okno się nie otwiera, uruchom `nginehub.exe --report`. Jeśli program w ogóle nie startuje, użyj [zwykłego formularza](https://github.com/matiserv/NGineHub/issues/new?template=bug_report.yml).

Raport pozostaje na Twoim komputerze, dopóki sam go nie udostępnisz. Zobacz, [co zawiera raport i jak chroni Twoje dane](docs/diagnostics.md) (po angielsku).

## Licencje

[**MPL-2.0**](LICENSE) obejmuje NGineHub, wspólny rdzeń i wbudowane integracje z poniższymi wyjątkami. [**MIT**](sdk/LICENSE) obejmuje SDK integracji, efektów RGB, API, ChatMix, OLED i Game RGB, ich przykłady, [protokół OLED](core/runtime/src/oled_sdk.rs) oraz [wspólny transport przez potoki](core/runtime/src/sdk_pipe.rs). Zewnętrzne składniki zachowują własne licencje. Zobacz [zakres licencji i zasady dystrybucji](docs/licenses.md).

Otwórz **Ustawienia → O programie**, aby sprawdzić numer wersji, przeczytać obie licencje offline lub otworzyć wykaz zależności dołączony do paczek Windows. Archiwa linuksowe zawierają pliki `LICENSE` oraz `THIRD-PARTY-NOTICES.txt`.

NGineHub jest niezależnym projektem open source, niezwiązanym z producentami wymienionego sprzętu. Nazwy marek i modeli należą do ich właścicieli. Używamy ich, żeby wskazać obsługiwane urządzenia i ograniczenia poszczególnych funkcji. Zobacz [informacje o projekcie i znakach towarowych](NOTICE.md#polski) oraz [zasady dodawania grafik](CONTRIBUTING.md#device-artwork).

[GitHub](https://github.com/matiserv/NGineHub) · [Zgłoszenia](https://github.com/matiserv/NGineHub/issues) · [English](README.md)
