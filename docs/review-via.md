# QmkNgine na Windows

QmkNgine obsługuje klawiatury z firmware'em QMK, które rozmawiają przez Vial albo VIA. Nie ma listy modeli. Klawiatura sama mówi, co potrafi.

**Nic z tej listy nie było jeszcze sprawdzone na sprzęcie.** Bajty pochodzą z opisów poniżej, a testy sprawdzają je na klawiaturach udawanych w pamięci. Protokół opisuje [qmk.md](protocols/qmk.md).

## Co można ustawić

| | Vial | VIA |
| --- | --- | --- |
| Efekt, jasność, kolor | tak | tak, w matrycy RGB i podświetleniu obudowy |
| Tempo | tak | tylko w matrycy |
| Podświetlenie jednokolorowe | efekt i jasność | efekt i jasność |
| Kolory z programu | osobny kolor każdej diody, gdy firmware ma VialRGB | jeden kolor całej klawiatury |
| Klawisze | pierwsza warstwa i warstwa Fn | nie |

Ustawienia zostają w pamięci klawiatury. Kolory z programu trafiają tylko do pamięci roboczej, a po oddaniu świateł wraca poprzedni efekt.

## Rozpoznawanie

- Klawiatura musi mieć kolekcję HID `FF60`, `61`. Program sprawdza to w opisach Windows, bez otwierania urządzeń.
- Taką kolekcję mają też inne urządzenia. Po otwarciu strony klawiatura dostaje same pytania, a urządzenie bez poprawnej odpowiedzi znika z listy.
- Klawiatury, które ma już NubiNgine, DarkNgine albo GeneNgine, zostają u nich. Pomijane są też numery USB marek z własną integracją.
- Vial ma znacznik w numerze seryjnym, więc od razu trafia do wspólnego RGB. Klawiatura VIA trafia tam dopiero po pierwszym otwarciu jej strony, bo wcześniej nie wiadomo, czy ma diody.

## Klawisze

- Panel pokazuje pierwszą warstwę i warstwę, do której prowadzi pierwszy klawisz Fn. Klawiszowi można dać zwykły klawisz, multimedia, przycisk myszy albo warstwę od 1 do 3. Inne działanie, na przykład makro, zostaje jako „Inny” i zmienia się dopiero wtedy, gdy wybierzesz coś innego.
- Klawisze głównego bloku mają nazwy z położenia, pozostałe z działania. Klawisz bez znanego działania, na przykład Fn, dostaje nazwę najbliższego wolnego klawisza. Po ponownym uruchomieniu programu taki klawisz spoza głównego bloku może mieć inną nazwę.
- Przed zapisem program sprawdza, czy klawisza nie zmienił w tym czasie Vial.
- Pokrętła i makra zostają w aplikacji Vial.
- Zmiana klawiszy działa także na zablokowanej klawiaturze Vial. Program nigdy jej nie odblokowuje, a kodów bootloadera, restartu i kasowania ustawień nie da się wybrać.

## Dlaczego VIA nie ma zmiany klawiszy

Klawiatura Vial nosi w sobie opis układu, a VIA nie podaje nawet liczby wierszy i kolumn. Opisy leżą w osobnym repozytorium [the-via/keyboards](https://github.com/the-via/keyboards). Nie dołączamy ich, bo mają licencję GPL-3.0, a program MPL-2.0, i jest ich ponad dwa tysiące, więc trzeba by je stale aktualizować. Program nie pobiera ich też z sieci. Klawisze takiej klawiatury zmienisz w aplikacji VIA.

## Czego nie wiadomo

- Które efekty zna firmware VIA. Panel pokazuje ich numery, a gdy klawiatura efektu nie ma, wraca poprzedni i panel zgłasza, że zmiany nie potwierdzono.
- Gdy klawiatura ma i matrycę, i podświetlenie obudowy, panel pokazuje tylko pierwsze.
- Jak zachowa się firmware z własnym, zmienionym protokołem. Nieznana wersja VIA lub Vial zostaje bez obsługi.

## Dane z klawiatury

Opis układu jest spakowany w XZ. Rozpakowuje go [lzma-rust2](https://crates.io/crates/lzma-rust2), biblioteka w czystym Ruście na licencji Apache-2.0. Program przyjmuje najwyżej 32 KiB archiwum, 1 MiB po rozpakowaniu, matrycę 64 na 64 i 512 klawiszy. Uszkodzony opis odbiera tylko zmianę klawiszy. Podświetlenie działa dalej.

## Źródła

Z tych projektów pochodzą fakty o protokole. Kodu nie kopiowaliśmy.

- [QMK](https://github.com/qmk/qmk_firmware), `quantum/via.c` i kody klawiszy.
- [vial-qmk](https://github.com/vial-kb/vial-qmk), `quantum/vial.c`, `via.c` i `vialrgb.c`.
- [vial-gui](https://github.com/vial-kb/vial-gui): opis układu, warianty i kody klawiszy w obu wersjach.
- [Aplikacja VIA](https://github.com/the-via/app): wersje protokołu, kanały podświetlenia i menu efektów.

Testy uruchomisz poleceniem `cargo test --locked -p via --lib`.
