# RocNgine na Windows

RocNgine rozmawia z urządzeniami ROCCAT i Turtle Beach bez Swarma i Swarma II. Większość modeli używa raportów funkcji HID, których pierwszy bajt jest numerem polecenia. Kone Pro Air, Kain 200 i Stealth 600 mają osobne protokoły.

**Nic z tej listy nie było jeszcze sprawdzone na sprzęcie.** Bajty pochodzą z opisów poniżej, a testy sprawdzają je na urządzeniach udawanych w pamięci. Dla Kovy, Tyona, Kone EMP, Kaina 120 i Kone AIMO Remastered testy używają profili nagranych z prawdziwych myszy.

## Co można ustawić

| Urządzenia | Ustawienia | Kolory z programu |
| --- | --- | --- |
| Kone AIMO, Kone AIMO Remastered | profil, poziomy DPI, odpytywanie, prostowanie linii, czas reakcji przycisków, jasność | 11 stref |
| Kone XP | profil, poziomy DPI, odpytywanie, prostowanie linii, jasność, gaszenie diod | 20 stref |
| Kone Pro | profil, poziomy DPI, odpytywanie, czas reakcji przycisków, jasność | lewa i prawa strona |
| Kain 120, Burst Pro | profil, poziomy DPI, odpytywanie, jasność | rolka i logo |
| Kain 100, Burst Core | profil, odpytywanie, jasność | rolka |
| Kone EMP | profil, poziomy DPI, odpytywanie | lewa i prawa strona |
| Kova, Kova AIMO, Nyth, Tyon | profil, poziomy DPI, odpytywanie | jeden kolor całej myszy |
| Kone Pro Air | poziomy DPI, odpytywanie, prostowanie linii, czas reakcji przycisków, gaszenie diod, bateria | nie |
| Kain 200 | tylko bateria | nie |
| Vulcan 100, 120, TKL, Pro, TKL Pro, II, II Mini, II Max, Pyro, Turtle Beach Vulcan II, II TKL i II TKL Pro | brak | każdy klawisz osobno |
| Ryos MK FX | brak | każdy klawisz, ale tylko 7 poziomów każdej barwy |
| Magma, Magma Mini | brak | 5 stref |
| Horde AIMO | brak | 6 stref |
| Sense AIMO, Sense AIMO XXL | brak | lewa i prawa strona |
| Turtle Beach Stealth 600 Gen 3 | odsłuch i czułość mikrofonu, głośność komunikatów, uśpienie, bateria | nie dotyczy |

Pełna lista z numerami USB jest w [katalogu](../integrations/roccat/src/catalog.rs), a protokoły w [protocols/](../integrations/roccat/src/protocols/).

Listy poziomów DPI nie da się skrócić, gdy mysz ma włączone na przykład tylko poziomy drugi i czwarty. Panel pokazuje wtedy same wartości. Osobną czułość w pionie widać tylko wtedy, gdy różni się od poziomej.

## Pamięć urządzenia

- Myszy zapisują ustawienia w wybranym profilu w swojej pamięci. Program odczytuje cały profil, zmienia bajty wybranych ustawień, liczy sumę kontrolną i po zapisie sprawdza wynik. Przyciski, makra i zapisane efekty zostają bez zmian.
- Czas reakcji przycisków w Kone Pro jest wspólny dla wszystkich profili.
- Zła suma kontrolna, inny numer profilu albo wartość spoza zakresu przerywają odczyt. Bez poprawnego odczytu program niczego nie zapisuje.
- Kone Pro Air nie ma sumy kontrolnej, więc program sprawdza zakres każdego pola, a nieznane bajty odsyła bez zmian.
- Program nie ma poleceń aktualizacji, trybu rozruchowego, resetu, parowania, kalibracji, makr ani zapisu przycisków. Testy sprawdzają listę raportów używanych do kolorów i do Kone Pro Air. W Stealth 600 można zapisać tylko cztery ustawienia z listy.

## Kolory z programu

Kolory na żywo nie trafiają do pamięci urządzenia. Program przejmuje diody osobnym poleceniem, a po zakończeniu, po błędzie i przy zamknięciu oddaje je i urządzenie wraca do własnego efektu. Jeśli program zostanie przerwany siłą, wystarczy odłączyć urządzenie. Modele, dla których nikt nie opisał oddania diod, nie dostają kolorów.

- Kova, Nyth i Tyon przyjmują przez Talk FX jeden kolor dla wszystkich diod.
- Klawisze spoza wspólnego rysunku, czyli klawisz obok lewego Shift, Print Screen, menu i multimedia, biorą kolor sąsiednich klawiszy.
- Vulcan II Max ma pod częścią klawiszy drugą diodę. Dostaje ona kolor swojego klawisza, a podpórka pod nadgarstki kolory dolnego rzędu.
- Vulcany od wersji Pro inaczej zapisują długość ramki od oprogramowania 1.16, więc program najpierw odczytuje wersję. Jeśli się nie uda, nie wysyła kolorów.
- Sense AIMO wraca zawsze do pierwszego profilu, bo aktywnego nie da się odczytać.

## Swarm i OpenRGB

Zamknij Swarm albo Swarm II, zanim zmienisz ustawienia. Oba programy najpierw wybierają profil, a potem go czytają, więc razem mogą sobie przeszkadzać. Program tego nie wykrywa, ale odrzuca profil z innym numerem.

OpenRGB uruchamiany przez NGineHub nie szuka urządzeń ROCCAT i Turtle Beach. Osobno uruchomiony OpenRGB może nimi sterować, więc nie włączaj w nim tych samych urządzeń.

## Tylko rozpoznawane

| Model | Powód |
| --- | --- |
| Burst Pro Air, Kone XP Air | źródła podają różne polecenia, a oddania diod nikt nie opisał |
| Kone Pure Ultra | tylko jedno źródło |
| Kone Air, Pure Air, Pure SEL, Kone Pure SE i SEL, Owl-Eye, Kiro, Savu | brak opisu albo opis, którego nikt nie potwierdził |
| Leadr | opis powstał bez sprawdzenia na myszy |
| Vulcan 80, Vulcan II Mini Air, Horde | brak opisu kolorów na żywo |
| Ryos MK, Glow, MK Pro, TKL, TKL Pro | brak diod albo tylko jedna barwa, której wspólne efekty nie obsługują |
| Turtle Beach KP7 | nie wiadomo, jak oddać diody |
| Elo 7.1 USB | znane są kolory, ale nie ich oddanie |
| Elo 7.1 Air | znany jest zapis uśpienia bez odczytu, a źródła różnie tłumaczą poziom baterii |
| Syn Pro Air, Syn Max Air, Khan AIMO | brak potwierdzonego opisu ustawień |

Mikrofonu Torch program nie wykrywa. Dla Turtle Beach Kone II, Burst II Air, słuchawek Stealth 700, Stealth Pro i Atlas nie znaleźliśmy ani numerów USB, ani opisu protokołu, więc nie ma ich na liście. Starszych myszy Kone, Pyra i Lua oraz klawiatur Isku, Suora, Sova i Skeltr też jeszcze nie obsługujemy.

## Czego nie wiadomo

- Czy numery stron HID się zgadzają. Dla Kaina 100 i 120, Nytha, Kone EMP i Ryos MK FX źródła ich nie podają, więc program wybiera kolekcję po numerze raportu. Zły wybór kończy się brakiem odpowiedzi, a nie zapisem.
- Jaka jest tabela czułości Kaina 100 i Burst Core. Panel nie pokazuje w nich poziomów DPI.
- Jak ustawić czas reakcji przycisków w Kone XP. Źródła podają co innego, więc panel go nie pokazuje.
- Gdzie leżą klawisze U i P w Vulcanie II Max. OpenRGB i SignalRGB zamieniają je miejscami, a program używa kolejności z OpenRGB.
- Czy Stealth 600 dla konsol działa tak samo. Obsługujemy wersję na PC, znaną z jednego projektu, który sprawdzono na sprzęcie.

## Źródła

Z tych projektów pochodzą fakty o protokołach. Kodu nie kopiowaliśmy.

- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), sterowniki Roccat i TurtleBeach.
- [Wtyczki SignalRGB](https://gitlab.com/signalrgb/signal-plugins), kolejność diod i układ ustawień nowszych myszy.
- [Eruption](https://github.com/eruption-project/eruption), numery USB, Kain 200 i Kone Pro Air.
- [rockcat-swarm](https://github.com/crt0512/rockcat-swarm), nagrania i układ ustawień myszy, Talk FX, Ryos MK FX i Horde AIMO.
- [rossat-swarm](https://github.com/TheElevatedOne/rossat-swarm), Kone AIMO Remastered.
- [roccat-tools](https://github.com/ngg/roccat-tools), Kova, Nyth, Tyon, Kone EMP i Ryos.
- [roccat-konepro-linux](https://github.com/Tobbesson/roccat-konepro-linux), Kone Pro.
- [rka-control](https://github.com/Squ1dd13/rka-control), Kone AIMO.
- [tb-stealth600](https://github.com/Jcbeleno/tb-stealth600), Stealth 600 Gen 3.
- [HeadsetControl](https://github.com/Sapd/HeadsetControl), słuchawki Elo 7.1.

Testy uruchomisz poleceniem `cargo test --locked -p roccat --lib`.
