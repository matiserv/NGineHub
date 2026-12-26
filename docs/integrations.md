# Jak podłączyć markę do NGineHub

NGineHub ma całe okno: rysunki urządzeń, zakładki, efekty, animacje, podgląd na żywo, zapis i komunikaty. Integracja opisuje sprzęt i z nim rozmawia. Dzięki temu każda marka wygląda i działa tak samo, w hubie i we własnym oknie.

## Co podaje integracja

| Potrzeba | Typ | Co z tego powstaje |
| --- | --- | --- |
| Lista urządzeń | `device_panel::Device` | strona z nagłówkiem, zakładkami i rysunkiem |
| Ustawienia w pamięci sprzętu | `device::Connection`, `device::Settings` | edycja na rysunku, wykresy, zapis i cofanie |
| Rozmieszczenie diod | `lights::Shape` | katalog efektów, malowanie i podgląd |
| Wysyłanie kolorów | `lights::Output` | własny efekt i wspólne RGB |
| Wygląd konkretnego modelu | `artwork::Artwork` | własna grafika na stronie i na liście urządzeń |
| Coś, czego nie ma żadna inna marka | `device_panel::Editor` | kolejna zakładka tej samej strony |
| Obróbka dźwięku w komputerze | `Integration::sound` | zakładki wspólnej strony Audio |
| Opcje całej marki | `Integration::settings` | zakładka we wspólnych Ustawieniach |

Stronę otwiera `device_panel::mount`, `mount_with` albo `mount_from`. Własne okno marki to mały program z `launchers/src/bin`. Uruchamia on `nginehub.exe --only <id>`, czyli tę samą stałą `Integration` bez reszty huba. Interfejs jest więc na dysku raz, a nowa marka zajmuje tyle, co jej protokoły i rysunki.

## Co gdzie należy

- **Strona urządzenia** ma tylko to, co dotyczy tego egzemplarza: ustawienia w jego pamięci, światła i ekran.
- **Audio** ma miks, korektory i mikrofon. Pasma korektora zapisane w słuchawkach podaj jak zwykłe ustawienia (`Setting::EqualiserBand`). Program sam przeniesie je z karty urządzenia na stronę Audio.
- **Ustawienia** mają silnik, zgody i przenoszenie danych. Autostart podaj w `Integration::startup`, a przełącznik powstanie sam.
- Gdy edytor marki uzupełnia zwykłe ustawienia, wskaż ich temat w `Editor::joins`. Układ ekranu OLED i jego jasność są dzięki temu na jednej zakładce.

## Baterie

Podaj poziom w `Settings::battery_percent`, a w `Settings::charging` to, czy urządzenie się ładuje (`None`, gdy tego nie mówi). W polu `batteries` stałej `Integration` wystarczy wtedy lista urządzeń:

```rust
batteries: Some(|_| Box::new(|| ngine_ui::ask_batteries(connected()))),
```

- Pasek okna, ikony obok zegara i powiadomienia powstają z tego same.
- Hub pyta co minutę. Gdy zwykły odczyt jest długi, dodaj krótszy w `Connection::battery`.
- Marka z własnym silnikiem zwraca gotowe `Reading` z jego stanu i nie uruchamia go tylko po to.
- `instance` ma być taki sam jak w `detect`. Dzięki temu kliknięcie baterii otwiera właściwą stronę.

## Miejsca na rysunku

Położenie wynika z nazwy, więc integracja nie podaje współrzędnych przycisków.

- Przyciski myszy nazywaj wariantami `MouseButton`. `Extra(n)` dostaje tylko numer pod rysunkiem.
- Strefy świateł nazywaj wariantami `LightZone`.
- Klawiatura z diodą pod każdym klawiszem to `Shape::Keys`. Inny układ to `Shape::board` z rozmiarem w klawiszach. Gdy wiesz, nad którą diodą leży klawisz, dodaj `Spot::under(kod HID)`.
- Punkt zadziałania, poziomy DPI i pasma korektora stają się wykresem, jeśli mają wartość `Input::Range`.

## Własna grafika modelu

Każdy rodzaj urządzenia ma wspólny rysunek. Marka może go podmienić dla wybranych modeli w polu `artwork` stałej `Integration`. Zmienia się tylko obraz i miejsca na nim. Podpisy, kolory na żywo, klikanie i malowanie zostają wspólne.

```rust
Artwork::new(
    DeviceKind::Mouse,
    &["Rival 5"],
    (516., 1010.),
    Picture::Svg(include_str!("../art/rival-5.svg")),
)
.buttons(&[(MouseButton::Back, Place::left(0.095, 0.564))])
.zones(&[(LightZone::Logo, Place::right(0.5, 0.903))])
```

- `models` porównuje całe słowa nazwy, więc „Rival 5” nie pasuje do „Rival 500”. Przy kilku trafieniach wygrywa dłuższa nazwa.
- Obraz to `Picture::Svg`, `Picture::Png` albo `Picture::Drawn`, czyli funkcja, która sama rysuje urządzenie i dostaje aktualne kolory diod. SVG musi mieć w nagłówku `width`, `height` i `viewBox`.
- `Place::left` i `Place::right` prowadzą linię do podpisu z tej strony, `Place::inside` kładzie mały kafelek na rysunku. Położenie to część szerokości i wysokości obrazu.
- `buttons`, `zones` i `parts` podaj tylko tam, gdzie zwykłe miejsce nie pasuje. Strefa bez nazwy to `LightZone::Extra` z numerem od 1. Przycisku, którego położenia nie znasz, nie zgaduj: dostanie numer pod rysunkiem.
- Na klawiaturze obraz jest obudową. `keys` mówi, gdzie zaczyna się blok klawiszy i ile ma kolumn, a klawisze rysuje program.
- Rysuj urządzenie bez świecących diod: kanał światła ma wyglądać jak zgaszony klosz, bo kolory nakłada program. Światło pada z lewej u góry, a tworzywa są grafitowe, bez niebieskiego odcienia. Bez tekstu, czcionek i znaków producenta. Obejrzyj wynik przy wysokości 300 i 64 pikseli na tle `#16181d`.
- Wspólne rysunki leżą w `core/ui/art`, a ich diody dorysowuje `device_art.rs`. Proporcje pliku muszą się zgadzać z `dimensions`.
- Dodawaj wyłącznie rysunki, które wolno rozpowszechniać. Zdjęcia i grafiki producenta zwykle tego nie dopuszczają.

Przykłady: [SteelSeries](../integrations/steel/panel/src/art.rs), [Logitech](../integrations/life/panel/src/art.rs), [HyperX](../integrations/hyper/src/art.rs).

## Światła na żywo

- Efekty liczy `lights::Renderer`, a wybrany wygląd trzyma `lights.json`. Integracja niczego tu nie zapisuje.
- Kolory nadają kolejno: gra, wspólne RGB, własny efekt, a na końcu samo urządzenie.
- Każdą wysłaną klatkę publikuje `live::Publisher`. Stąd podgląd pokazuje dokładnie to, co dostaje sprzęt.
- Do kolorów na żywo wolno użyć tylko poleceń, które nie zapisują pamięci. Jeśli model takich nie ma, zostaw `lights: None`. Panel pokaże wtedy efekty zapisane w urządzeniu. Gdy model przyjmuje kolor tylko z zapisem w pamięci, ustaw `Lights.still`: strona zaproponuje wyłącznie efekty bez ruchu.
- `shared_rgb: false` przy modelu z diodami oznacza, że świeci tylko własnym efektem. Użyj tego, gdy sterowanie odbiera urządzeniu część przycisków.
- Wygląd ze starszej wersji przenosi `lights::adopt`. Nie zastąpi nowszego wyboru użytkownika.

## Uczciwy stan

- `Origin::Device` oznacza odczyt z urządzenia, `Remembered` ostatni zapis programu, a `Assumed` wartości początkowe.
- `Storage` mówi, czy zapis przetrwa odłączenie.
- Model bez potwierdzonego protokołu zgłoś bez `connection`. Program go rozpozna i niczego do niego nie wyśle.
