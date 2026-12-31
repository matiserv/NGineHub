# Architektura interfejsu NGineHub

> Wszystkie komponenty UI, zarówno podstawowe, jak i złożone, muszą należeć do wspólnej warstwy interfejsu. Integracje dostarczają dane, możliwości sprzętowe i składają widoki ze wspólnych komponentów. Jeśli brakuje komponentu, należy dodać go do core, zamiast implementować go wewnątrz integracji. Zasada obowiązuje wszystkie moduły NGineHub, bez wyjątków.

## Granice odpowiedzialności

| Warstwa | Odpowiedzialność | Przykład |
| --- | --- | --- |
| Integracja | Wykrywanie, możliwości, dane o geometrii, mapowanie przycisków, wymiana danych z urządzeniem | Rejestruje rozdzielczość LCD i pakuje gotową klatkę |
| `core/runtime` | Modele urządzeń, walidacja, telemetria, ScreenNGine, współpraca procesów | Oblicza pojedynczą klatkę w fizycznej rozdzielczości |
| `core/ui` | Okna, nawigacja, kontrolki GPUI, obsługa zdarzeń, edytory, dostępność, informacja o błędach | Edytuje warstwy i prezentuje tę samą wartość na karcie Dashboardu |
| `core/platform` i `core/tray` | Dialogi systemowe, akcje powłoki, wspólne menu zasobnika | Windows obsługuje zgodę na operację administracyjną |
| Hub i programy marek | Rejestracja i uruchamianie tego samego hosta | Parametr `--only` wybiera dostawcę |

Wspólny komponent może początkowo mieć jednego użytkownika. Przy dodawaniu drugiej marki trzeba uzupełnić dane wejściowe lub możliwości komponentu. Protokół USB, identyfikatory raportów i dobór poleceń pozostają w adapterze. Kod core nie importuje pakietów integracji.

## Dodawanie urządzenia

1. Zgłoś `DetectedDevice` z rodzajem, identyfikatorem egzemplarza i obsługą RGB. Nazwa handlowa jest podpisem. Nie służy do zatwierdzania zapisów.
2. Przekaż model `device::Settings`, obsługiwane wejścia, dostępne zakresy, jednostki i źródło odczytu. Podaj geometrię przez `Shape`, `Artwork` i pozycje kontrolek. Przy braku potwierdzonego układu udostępnij listę.
3. Wybierz `device_panel::mount` albo wariant dla dodatkowych sekcji. `Editor::joins` dokłada sterowanie do istniejącego tematu. `Editor::group` grupuje tematy według czynności. Widok zaawansowany może dostarczyć stan przez `panel::Controller`. Jego metoda `content` zwraca `panel::Content` z gotowych komponentów.
4. Przekaż wspólne źródła dźwięku, makr i baterii, jeśli sprzęt je obsługuje. Zarejestruj każdą powierzchnię ekranu z osobnym stabilnym ID i identyfikatorem urządzenia nadrzędnego. Integracja określa tryb transmisji, dopuszczalne tempo i format raportów.
5. Jeśli brakuje elementu, dodaj go w core razem z modelem i testem. Sprawdź równoważne możliwości dwóch dostawców, brak danych, błędne wartości, dwa takie same urządzenia i ponowne podłączenie.

Szczegóły API opisuje [instrukcja integracji](integrations.md). Ograniczone konstruktory `PanelView` i `Content` w [panel.rs](../core/ui/src/panel.rs) uniemożliwiają podanie dowolnego widoku przez standardowe pola integracji. Kontroler otrzymuje kontekst stanu. Wywoływanie z niego natywnych dialogów, rysowanie i montowanie własnych kontrolek omijałyby wspólną obsługę interakcji.

## Tożsamość i nawigacja

Skan w tle publikuje `Inventory` i powiązany [katalog urządzeń](../core/ui/src/directory.rs). Panel boczny, Dashboard i wybór funkcji używają tej samej migawki. Funkcje jednego urządzenia można połączyć po zgodnej integracji i znanym identyfikatorze. Dwa egzemplarze tego samego modelu zachowują osobne adresy. Oznaczenia #1 i #2 służą wyłącznie czytelności.

Historia przechowuje cel, rolę, dostawcę, sekcję i identyfikator egzemplarza. Odłączenie nie może skierować edycji do drugiego egzemplarza. Przy niejednoznacznym adresie użytkownik wybiera urządzenie. Pozycje boczne są przewijane, a ustawienia i integracje pozostają u dołu.

Panel urządzenia i przypisania korzystają z tej samej sceny klawiatury lub myszy, pozycji przycisków i odczytanego oświetlenia. `Picture::Svg`, `Picture::Png` i `Picture::Keyboard` opisują zasób lub obudowę. Obsługę wyboru, świateł, znaczników i pól aktywnych realizuje wspólna warstwa.

## Edytor RGB

Studio, grupa, urządzenie i profil gry używają [jednego edytora](../core/ui/src/lighting.rs). Widok przekazuje cel i sposób zmiany szkicu. Wyszukiwanie, ulubione, własne pliki i kafelki obsługuje [galeria](../core/ui/src/lighting/gallery.rs). [Formularz](../core/ui/src/lighting/options.rs) tworzy kontrolki według parametrów efektu. Rysunek urządzenia służy też do malowania klawiszy i stref, a mapa Studio do rozmieszczania urządzeń.

1. Zarejestruj efekt w [katalogu](../core/runtime/src/desk/catalogue.rs). Zachowaj osobne identyfikatory `SyncMode` dla różnych animacji. W katalogu umieść reguły dostępności, tłumaczenia nazw i dobór parametrów. Sprawdź też identyfikator publicznego API.
2. Udostępnij obliczenia przez `SyncFrame`. [Lokalny profil](../core/runtime/src/desk/local.rs) korzysta z tej samej klatki na powierzchni urządzenia. Tryb biurka zachowuje pozycję egzemplarza. Źródła dostępne wyłącznie lokalnie, np. historia klawiszy, korzystają z `Moment`. Stare pliki `lights.json` zachowują poprzedni sposób renderowania do wyboru efektu lub ustawienia wymagającego `studio_v1`.
3. Przetestuj efekt w [testach zgodności](../core/runtime/src/desk/local/tests.rs) i w galerii. Miniatury używają danych próbnych. [Kolejka obrazów](../core/ui/src/lighting/reel.rs) przyjmuje najwyżej jedno zamówienie na widoczny kafelek naraz. Nie uruchamiaj na potrzeby miniatur sterowników ani przechwytywania wejść.

Podgląd i Studio korzystają z [zegara okna](../core/ui/src/motion.rs). Na karcie urządzenia widoczność rysunku i osobnych kontrolek stref wyznacza obszar przewijania. Gdy wszystkie znikną z ekranu, panel przestaje próbkować klatki. Zapis i odczyt zmian profilu działają niezależnie od rysowania. Częstotliwość transmisji do sprzętu ustala sterownik.

Na Windows polecenie `cargo run --release -p nginehub --example preview -- --device --mouse --steel-mice` otwiera symulację z geometrią Rival 5, Aerox 3 i Rival 310. Po wybraniu animacji sprawdź też zakładkę przycisków, przewinięcie rysunku poza ekran i powrót. Symulator przechowuje ustawienia oddzielnie i nie wysyła poleceń do myszy.

Panel [przechowuje geometrię i indeks klawiszy](../core/ui/src/device_panel/light.rs) do zmiany urządzenia lub układu jego diod. Ruch miniatur ma własny zegar. Zmiany suwaka trafiają do podglądu od razu. Panel łączy pośrednie zapisy, zapisuje w tle i pilnuje kolejności przy zamykaniu. Zapisane wyglądy kopiują parametry do bieżącego celu bez przełączania profilu biurka.

## Dashboard i Ekrany

W [telemetrii](../core/runtime/src/telemetry.rs) `Metric` określa pomiar, jednostkę, nazwę oraz powiązanie ze starszym identyfikatorem widżetu. `Snapshot` przechowuje wynik. `Reading` podaje liczbę, sformatowaną wartość i opcjonalny udział dla wielkości procentowych. `History` utrzymuje do 60 ostatnich rzeczywistych próbek. Kolejna klatka tej samej próbki nie wydłuża wykresu. Brak danych lub długa przerwa przerywa serię.

Wątek pomiarowy pracuje na żądanie. Po wygaśnięciu żądań kończy pracę. W Windows i Linuksie procesy korzystają z pamięci współdzielonej z jednym właścicielem grupy pomiarów. Po jego zakończeniu odbiorca może przejąć próbkowanie. Niedostępność tego mechanizmu pozwala wrócić do próbkowania lokalnego. Dostępność temperatury GPU jest niezależna od odczytu VRAM i obciążenia. Stan baterii publikuje monitor urządzeń. Widżet odwołuje się do wybranego źródła bez ponownego otwierania HID.

- **Dashboard** przechowuje kolejność, przypięcia i szerokości w lokalnym pliku `dashboard.json`. Siatka ma od jednej do trzech kolumn. Domyślnie pokazuje urządzenia, Studio RGB, szybkie akcje oraz dostępne baterie. Pomiarów systemowych użytkownik dodaje tyle, ile potrzebuje. Tryb edycji obsługuje przesuwanie nagłówkiem, zmianę szerokości uchwytem, alternatywne przyciski, przywracanie układu, anulowanie i zapis.
- **Narzędzia → Ekrany** to jeden edytor dla wielu powierzchni. Model projektu zachowuje położenie, wielkość, kolejność i kolor warstw, strony oraz stan sterowania. Domyślna przestrzeń robocza zależy od możliwości sprzętu. Podgląd i wyjście korzystają ze wspólnego renderera. Na ekranie jednobitowym tekst powstaje z całych pikseli, a zdjęcia zachowują dithering. LCD obsługuje kolor i gradienty. Okrągły panel odcina narożniki także w klatce wysyłanej do sprzętu.

Oba edytory przechowują szkice podczas nawigacji. Zapis porównuje aktualny projekt z wersją odczytaną podczas otwierania. Przy zmianie po stronie drugiego procesu nie należy nadpisywać projektu. UI nie może potwierdzić zapisu do urządzenia na podstawie samego podglądu. Sposób działania wcześniejszych stron i zgód opisuje [migracja OLED](screen-oled.md).

## Nakładka w grze

Na Windows [edytor nakładki](../core/ui/src/osd.rs) przechowuje szkic ustawień, a [obserwator](../core/ui/src/osd/background.rs) uruchamia pomiary podczas wyświetlania. [Odczyty silników](../core/runtime/src/osd_sources.rs) pochodzą z aktywnych usług. Wybór profilu na stronie konfiguracji nie jest potwierdzeniem zastosowania. Widoki baterii współdzielą dane monitora urządzeń. Wykresy i jednostki używają `telemetry::History` oraz `Snapshot`. Źródło FPS musi należeć do aktualnej gry.

[Pomiary procesu i PC](../core/runtime/src/osd_usage.rs) trafiają do wspólnego panelu z wątku roboczego. Dane GPU w obu kolumnach dotyczą tego samego adaptera. [PresentMon](../core/runtime/src/presentmon.rs) działa dla PID gry w osobnej sesji ETW. Własny plik CSV oraz wyjście programu trafiają do [tego samego parsera](../core/runtime/src/osd_metrics/frames.rs). Seria czasów aplikacji jest niezależna od wyświetleń i prezentacji bez klasyfikacji. Ukrycie panelu lub wyłączenie wydajności zwalnia pomiary i proces pomocniczy.

Podgląd i panel korzystają z tych samych [wierszy](../core/ui/src/osd/content.rs) i [renderera](../core/ui/src/osd/paint.rs). [Warstwa Windows](../core/platform/src/moments/overlay.rs) dostaje gotowy obraz i pilnuje geometrii, fokusu oraz przepuszczania wejścia. Po zmianie gry obserwator usuwa stan poprzedniego okna. Ustawienie nakładki działa niezależnie od zgody na rejestrację.

## Kontrola zmian

Uruchom `python -B scripts/check_ui_architecture.py` i `python -B -m unittest discover -s scripts -p "test_ui_architecture.py"`. Zadania Windows i Linux sprawdzają granice zależności pakietów oraz kodu. Kontrola uwzględnia m.in. zależności o zmienionej nazwie, kontrakty montowania, surowe widoki, obsługę zdarzeń, dialogi i zasobnik. Testy kompilatora i przegląd kodu uzupełniają kontrolę wzorców, która nie potrafi rozpoznać wszystkich form kodu generowanego.

Przed zmianą zachowania zweryfikuj ustawienia i migracje, cztery języki, małe i szerokie okno, obsługę klawiaturą i wskaźnikiem. [Raport zmian](ui-ux-review.md) zawiera zdjęcia okien GPUI oraz zakres sprawdzonych przypadków.
