# Plan: własny panel SteelSeries w Rust + GPUI

Plan z 25.12.2026, zrealizowany tego samego dnia. Jak program działa teraz, opisuje [README.md](README.md).
Najważniejsze odstępstwa:

- domyślnie dźwięk nie przechodzi przez program (0 ms), a kable są opcją;
- okno jest napisane na samym GPUI, bez `gpui-component`;
- osobne korektory Gry i Czatu bez opóźnienia liczy efekt wewnątrz Windows (`effect`), nie kabel;
- czysty głos trafia do Discorda przez efekt w mikrofonie, a kabel jest tylko drugą możliwością;
- program nazywa się SteelNgine;
- mikrofon używa szybszego modelu DeepFilterNet3 (około 10 zamiast 30 ms).

## 1. Decyzje

| Temat | Wybór |
| --- | --- |
| SteelSeries GG / Sonar | pełne zastąpienie; GG działa obok, dopóki nie przejdziemy listy z punktu 7 |
| ChatMix | osobne kanały Gra i Czat, każdy z własnym korektorem |
| Czyszczenie głosu | NVIDIA AFX i DeepFilterNet3, przełączane na żywo |
| Dodatki | RGB, makra i przypisania, ekrany OLED, efekty z gier |

## 2. Co masz dziś i co musi zostać

| Element | Obecne ustawienie |
| --- | --- |
| Arctis Nova Pro Wireless (`1038:12E0`) | wysokie wzmocnienie, mikrofon 10/10, sidetone 0, wyłączenie po 30 min, tryb „speed”, OLED 10/10 |
| Apex 7 TKL (`1038:1618`) | 5 konfiguracji, własna grafika OLED w pierwszej, 0 makr i 0 powiązań w bazie GG |
| Rival 5 (`1038:183C`) | 5000 DPI, 1000 Hz, trzy przyciski jako F1, F2, F3 |
| Kanał Gra | profil „słuchawki”: korektor parametryczny, wzmocnienie +12 dB, głośność 36% |
| Kanał Czat | korektor płaski |
| Mikrofon | HyperX QuadCast 2 (nie Arctis), profil „Less Nasal”: AI 100%, redukcja szumu 100%, uderzenia 100%, bramka -45 dB, stabilizator 50%, korektor 10 pasm |
| Wyłączone u Ciebie | Media, Aux, dźwięk przestrzenny, Smart Volume, usuwanie echa, tryb streamera, PrismSync, Moments |

Kanały Media i Aux są wyłączone, więc wystarczą trzy wirtualne kable: Gra, Czat, Mikrofon.

## 3. Budowa

```
Gry, system ──► kabel „Gra”  ──► korektor ─┐
                                           ├─ ChatMix ─► limiter ─► słuchawki Nova Pro
Discord     ──► kabel „Czat” ──► korektor ─┘      ▲
                                                  │ pokrętło stacji (USB)

QuadCast 2 ─► filtr dolny ─► AI (NVIDIA | DeepFilterNet3) ─► bramka ─► stabilizator
           ─► korektor ─► limiter ─► kabel „Mikrofon” ─► Discord, gry
```

Dwa procesy:

- **silnik**: audio, urządzenia USB, OLED, zasobnik. Działa stale, bez okna.
- **panel**: okno GPUI. Można je zamknąć albo może się wysypać, a dźwięk gra dalej.

| Warstwa | Czym |
| --- | --- |
| Okno | `gpui` 0.3 + `gpui-component` 1.1 (przypięty dokładnie do 0.3.0) |
| Urządzenia | `hidapi` 2.6 |
| Dźwięk | `wasapi` 0.28, korektory `biquad`, dopasowanie zegarów `rubato` |
| Czyszczenie głosu | `deep_filter` z repozytorium (wersja na crates.io jest z 2022 r.), NVIDIA AFX przez C API |
| Kable | VB-CABLE + pakiet A+B |

GPUI 0.3 na tym komputerze już działa: na nim powstał dzisiejszy QuadCast Control. Wezmę stamtąd sprawdzone
rozwiązania (ponowne łączenie USB, zasobnik, jedna instancja, obejście błędu `LNK1104`). Sam QuadCast Control
zostaje na razie osobnym programem.

### Dlaczego kable, a nie własny sterownik albo urządzenia Sonara

- Własny sterownik wymaga podpisu Microsoftu. Tryb testowy wymaga wyłączenia Secure Boot i bywa blokowany przez anti-cheaty.
- Według pomocy SteelSeries urządzenia Sonara znikają po jego wyłączeniu, więc nie można na nich polegać.

## 4. Co wiadomo o sprzęcie

| Urządzenie | Znane | Nieznane |
| --- | --- | --- |
| Nova Pro Wireless | pokrętło ChatMix, bateria słuchawek i zapasowa, sidetone, wzmocnienie, mikrofon, korektor 10 pasm, Bluetooth, tryb radia, wyjście liniowe, usypianie, OLED 128×64 | przełączanie ANC z komputera (znam tylko odczyt; przycisk na słuchawkach działa niezależnie) |
| Rival 5 | DPI, częstotliwość, 10 stref LED, kolor reakcji, przypisania przycisków, zapis w myszy | nic, co by blokowało |
| Apex 7 TKL | kolor każdego klawisza na żywo, jasność, zmiana profilu, OLED 128×40 | zapis efektów i makr do pamięci klawiatury, Rapid Tap |

Skutek dla klawiatury: efekty rysuje na żywo silnik, a makra działają programowo. Gdy silnik nie działa, klawiatura
pokazuje profil zapisany w niej przez GG. Jeśli zechcesz zapisu do pamięci, trzeba podejrzeć ruch USB z GG.

Protokoły biorę z otwartych projektów jako wiedzę, a kod piszę od zera. HeadsetControl, ggoled, Linux-Arctis-Manager
i OpenRGB są na licencji GPL, więc skopiowanie ich kodu narzuciłoby ją temu programowi.

## 5. Etapy

Każdy etap kończy się czymś, czego można używać. Najpierw Twoje priorytety.

### Etap 0: trzy próby, które mogą zmienić plan

1. **Pokrętło**: odczyt ChatMix ze stacji przy zamkniętym GG.
2. **Opóźnienie**: pomiar drogi kabel → silnik → słuchawki i ten sam pomiar dla Sonara jako punkt odniesienia.
3. **Głos**: jedno surowe nagranie z QuadCasta przepuszczone przez Sonara, NVIDIA i DeepFilterNet3, odsłuch bez podpisów.

Warunek przejścia: pokrętło działa, dźwięk gry ma najwyżej 20 ms dodatkowego opóźnienia i nie więcej niż Sonar, a co
najmniej jeden silnik głosu brzmi dla Ciebie nie gorzej niż Sonar.

### Etap 1: ChatMix

- Kanały Gra i Czat, korektory, limiter, płynna zmiana głośności bez trzasków.
- Import profilu „słuchawki” i głośności kanałów z Sonara.
- Gra jako wyjście domyślne, Czat jako domyślne urządzenie komunikacyjne, tak jak dziś.
- Proste okno: suwaki, balans, mierniki, korektor.
- Po zamknięciu lub awarii silnika domyślne wyjście wraca na słuchawki.

### Etap 2: mikrofon

- Cały tor z punktu 3, import „Less Nasal”, przełącznik silnika i odsłuch siebie.
- Gdy NVIDIA zawiedzie, silnik sam przechodzi na DeepFilterNet3 bez przerwania rozmowy.
- To samo czyszczenie dla głosu rozmówców na kanale Czat, domyślnie wyłączone.

### Etap 3: Nova Pro i ekrany OLED

- Wszystkie znane ustawienia stacji, baterie, powiadomienie o niskim stanie.
- Treści na obu ekranach: zegar, bateria, ChatMix, muzyka, statystyki komputera, własna grafika lub GIF, Discord.

### Etap 4: mysz, klawiatura, profile

- Rival 5 w całości. Apex 7 TKL: kolory, efekty, reakcja na klawisze, zmiana profili.
- Edytor makr i przypisań oraz profile przełączane po uruchomionej grze.

### Etap 5: efekty z gier

- Lokalny serwer zgodny z GameSense, z którym łączą się gry. Najpierw mod do Minecrafta, bo Minecrafta masz w bibliotece, potem CS2.
- Startuje dopiero po wyłączeniu GG, bo oba programy używają tego samego pliku z adresem.

### Etap 6: wyłączenie GG

- Lista z punktu 7, instalator, autostart. GG odinstalowujesz dopiero, gdy wszystko się zgadza.

## 6. Ryzyka

| Ryzyko | Co z tym robię |
| --- | --- |
| Żaden silnik nie dorówna AI z Sonara | rozstrzyga ślepy odsłuch w etapie 0; jeśli przegrają, wracamy do wariantu hybrydowego |
| Silnik padnie w trakcie gry i zapadnie cisza | osobny proces, automatyczny restart, powrót domyślnego wyjścia na słuchawki; Discord ustawiony na sztywno na kabel milczy do restartu silnika |
| Zegary kabla, mikrofonu i słuchawek się rozjadą | ciągłe dopasowanie próbkowania, test kilkugodzinny |
| Opóźnienie NVIDIA | dokumentacja go nie podaje, więc mierzę; dla DeepFilterNet3 źródła wtórne podają ok. 40 ms, jest też wariant szybszy |
| Licencja modeli NVIDIA | nie znalazłem warunków rozpowszechniania, więc modele pobierasz u siebie i nie trafią do instalatora |
| Makra programowe w grach z anti-cheatem | część gier może je ignorować lub karać; makra są wyłączane per gra |
| Discord na OLED | dostęp do stanu rozmowy może wymagać własnej aplikacji Discord; sprawdzę w etapie 3 |
| GPUI przed wersją 1.0 | wersje przypięte, aktualizacja świadoma |

## 7. Lista przed odinstalowaniem GG

- [ ] ChatMix działa przez tydzień bez zacięć
- [ ] korektor Gry brzmi jak „słuchawki” w Sonarze
- [ ] rozmówcy nie słyszą pogorszenia mikrofonu
- [ ] ustawienia Nova Pro, Rival 5 i Apex 7 TKL z punktu 2 są odtworzone
- [ ] grafika OLED i konfiguracje klawiatury przeniesione
- [ ] efekty działają w grach, w które grasz
- [ ] profile Sonara, które chcesz zachować, są wyeksportowane

Bez GG przepadają: aktualizacje firmware'u (trzeba je na chwilę zainstalować), AI ClearCast, gotowe presety gier
z chmury, Moments i 3D Aim Trainer. Dźwięku przestrzennego i trybu streamera nie planuję, bo masz je wyłączone.

## 8. Czego potrzebuję od Ciebie w etapie 0

1. Zamknięcia GG na czas testu pokrętła i pomiarów.
2. Instalacji [VB-CABLE](https://vb-audio.com/Cable/); na próbę wystarczy jeden darmowy kabel, pakiet A+B dopiero w etapie 1.
3. Klucza [NVIDIA NGC](https://catalog.ngc.nvidia.com/), wpisanego przez Ciebie u siebie, nie na czacie.
4. Około minuty nagrania głosu z typowym hałasem: klawiatura, wentylator.

## Źródła

- Nova Pro: [Linux-Arctis-Manager](https://github.com/elegos/Linux-Arctis-Manager), [HeadsetControl](https://github.com/Sapd/HeadsetControl), [nova-chatmix-linux](https://github.com/Dymstro/nova-chatmix-linux), [ggoled](https://github.com/JerwuQu/ggoled)
- Rival 5: [rivalcfg](https://github.com/flozz/rivalcfg). Apex 7 TKL: [apex-tux](https://github.com/not-jan/apex-tux), [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB)
- Głos: [DeepFilterNet](https://github.com/Rikorose/DeepFilterNet), [NVIDIA AFX](https://docs.nvidia.com/maxine/afx/latest/WindowsAFXSDK/GetStartedOnWindows.html)
- Kable: [licencja VB-Audio](https://vb-audio.com/Services/licensing.htm). Urządzenia Sonara: [pomoc SteelSeries](https://support.steelseries.com/hc/en-us/articles/29437606008973-Sonar-Virtual-Devices-Not-Appearing)
- Gry: [GameSense SDK](https://github.com/SteelSeries/gamesense-sdk). Okno: [GPUI](https://github.com/zed-industries/gpui), [GPUI Kit](https://github.com/longbridge/gpui-kit)

## Pozostałe urządzenia SteelSeries

- [x] opisy modeli w tabelach (`core/src/{mice,keyboards,lamps,headsets,nova}.rs`)
- [x] pakiety 76 wariantów myszy zgodne bajt w bajt z rivalcfg (602 wzorce)
- [x] osobne ustawienia dla każdego modelu, bez zapisu przed zgodą
- [ ] próby na sprzęcie innym niż Nova Pro Wireless, Rival 5 i Apex 7 TKL

## Efekty

- [x] 33 efekty świateł, 10 zestawów kolorów, kierunek i wielkość wzoru
- [x] 17 animacji OLED, 8 rodzajów ruchu elementów, 7 przejść, wygaszacz
