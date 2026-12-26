# WootNgine na Windows

WootNgine daje kolory każdemu klawiszowi klawiatur Wooting i przełącza ich profile. Czułość klawiszy zostaje w Wootility.

**Nic z tej listy nie było jeszcze sprawdzone na sprzęcie.** Bajty pochodzą z opisów poniżej, a testy sprawdzają je na klawiaturze udawanej w pamięci.

## Co można ustawić

| Modele | Numery USB `31E3` | Kolory z programu | Profile |
| --- | --- | --- | --- |
| One, Two | `1100`, `1200` | tak | tak |
| Two Lekker Edition, Two HE, Two HE (ARM) | `1210`, `1220`, `1230` | tak | tak |
| 60HE, 60HE (ARM), 60HE+, 60HE v2 | `1300`, `1310`, `1320`, `1340` | tak | tak |
| 80HE, 80HE+ | `1400`, `1410` | tak | tak |
| UwU RGB | `1510` | tak, trzy klawisze i 14 diod listwy | tak |
| UwU | `1500` | nie ma diod RGB | tak |

Tryb kontrolera do gier zmienia ostatnią cyfrę numeru na 1 albo 2. Program traktuje te numery jak tę samą klawiaturę. Cyfra F to tryb aktualizacji i takiego urządzenia program nie rusza.

Punkt zadziałania i Rapid Trigger mają polecenia odczytu `49` i `54`, ale układ ich danych zależy od wersji firmware'u i nikt go nie opisał. Zapis zmieniłby pamięć klawiatury, więc panel odsyła po te ustawienia do Wootility.

## Tylko rozpoznawane

| Model | Powód |
| --- | --- |
| One `03EB:FF01` i Two `03EB:FF02` | Firmware 1.x ma inny protokół kolorów. Po aktualizacji w Wootility klawiatura dostaje numer `1100` albo `1200` i pełną obsługę |

## Protokół

O protokole decyduje strona HID, a nie model. Długości raportów podaje Windows.

| | Strona `1337` | Strona `FF55` |
| --- | --- | --- |
| Polecenie, raport Feature | `00 D0 DA`, numer, profil, `00 00 00` | `01 D1 DA`, numer, profil, `00 00 00` |
| Odpowiedź, raport wejściowy | `D0 DA`, numer, stan, długość, dane | `01 D1 DA`, numer, stan, długość (2 bajty), dane |
| Kolory, raport wyjściowy | `D0 DA 0B` i 126 kolorów, jeden raport 256 B albo cztery po 64 B | raport 5: `D1 DA 0B` i 126 kolorów |

Kolor ma 16 bitów: pięć czerwieni, sześć zieleni i pięć niebieskiego, młodszy bajt pierwszy. Siatka ma 6 wierszy i 21 kolumn. Stan `66` oznacza odmowę.

Program zna tylko te polecenia. Żadne nie zapisuje pamięci klawiatury, czego pilnuje test.

| Numer | Znaczenie |
| --- | --- |
| 9 | liczba profili na stronie `1337` |
| 11 | aktywny profil |
| 23, 38 | włączenie profilu i wczytanie go do pamięci roboczej |
| 29 | wczytanie kolorów profilu |
| 32 | powrót do własnych kolorów klawiatury |
| 33 | początek pracy z kolorami |
| 55 | nazwa profilu. Na stronie `FF55` puste miejsce kończy liczenie profili |

## Kolory z programu

- Przed pierwszą klatką idzie `33`, a po oddaniu świateł `32`. Klawiatura wraca wtedy do efektu z profilu.
- Dioda leży tam, gdzie jej klawisz na rysunku. Dodatkowe klawisze ISO świecą jak lewy Shift i Enter, a wszystkie diody pod spacją mają jeden kolor.
- PrtSc, Pause i klawisze trybu nie mają miejsca na wspólnym rysunku, więc są osobnymi strefami.
- Położenie prawej strony 80HE jest przybliżone. Źródła podają tylko pola siatki.
- Listwa 80HE świeci dalej sama. Producent nie daje do niej dostępu.

## Wootility

Gdy działa Wootility, program niczego nie wysyła i prosi o jego zamknięcie. Sam go nie zamyka. Oba programy czytają odpowiedzi z tej samej kolekcji, więc mogłyby wziąć cudzą. Jeśli Wootility uruchomi się podczas animacji, program oddaje światła. Wersji w przeglądarce nie da się wykryć.

## Czego nie wiadomo

- Czy klawiatura sama wróci do swoich kolorów, gdy program zostanie przerwany siłą. Pomoże odłączenie.
- Gdzie na stronie `1337` leży numer profilu. Dwa programy wysyłają go w piątym bajcie, a opis wootswitch podaje ósmy. Program używa piątego i po zmianie sprawdza, czy profil się przełączył.
- Czy starsze One i Two podają w poleceniu 9 także profile analogowe. Gdy liczba nie pasuje do aktywnego profilu, panel nie pokazuje przełącznika.

## Źródła

Z tych projektów pochodzą fakty o protokole. Kodu nie kopiowaliśmy.

- [wooting-rgb-sdk](https://github.com/WootingKb/wooting-rgb-sdk), licencja MPL-2.0: numery USB, siatka, kolory, polecenia 19 i 30–33.
- [wooting-analog-sdk](https://github.com/WootingKb/wooting-analog-sdk): tryby kontrolera do gier.
- [Spis poleceń](https://gist.github.com/BigBrainAFK/0ba454a1efb43f7cb6301cda8838f432).
- [wootswitch](https://github.com/clemenscodes/wootswitch), dokument hid-protocol.md: strona `FF55` i profile.
- [Wooting-Profile-Switcher](https://github.com/ShayBox/Wooting-Profile-Switcher) i [woot](https://github.com/Atte/woot): przełączanie profili.
- [OpenRGB](https://github.com/CalcProgrammer1/OpenRGB), WootingKeyboardController: pola siatki 60HE, 80HE i UwU.
- [Zmiany w Wootility 5.0.0-beta.7](https://wooting.io/wootility/changelogs/5.0.0-beta.7): listwa 80HE i praca obok innych programów.

Testy uruchomisz poleceniem `cargo test --locked -p wooting --lib`.
