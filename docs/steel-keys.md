# SteelNGine i Apex Pro TKL

| Model (VID 1038) | RGB | Ekran | Ustawienia klawiszy |
|---|---|---|---|
| 1628, 2023 USB | indywidualne | OLED 128 × 40, wiersze | podgląd 5 profili, aktywacja, próg wtórny, Rapid Trigger, Rapid Tap dla formatu 8 |
| 1642, Gen 3 USB | indywidualne | OLED 128 × 40, strony | podgląd 5 profili, aktywacja i Rapid Trigger |
| 1630, Wireless 2023 przez odbiornik | indywidualne | brak potwierdzonego protokołu | dotychczasowe ustawienia globalne |
| 1632, Wireless 2023 przez kabel | indywidualne | brak potwierdzonego protokołu | dotychczasowe ustawienia globalne |

## Jak działa podgląd

Po otwarciu ładuje się profil 1. Numer wybrany w panelu określa wzorzec do odczytu. Klawiatura może mieć aktywny inny profil. Wybór numeru nie przełącza aktywnego profilu, a ponowne odczytanie wzorca nie cofa zmian na urządzeniu.

Zastosowanie zmian wysyła tymczasowo **całe pole** dla 68 czujników, również przy edycji pojedynczego klawisza. Pozostałe wartości tego pola pochodzą z wybranego wzorca i bieżących zmian. Wybierz wzorzec zgodny z używanym profilem. Nie ma zapisu do pamięci trwałej, kasowania ani przełączania profili. Rapid Tap pozwala włączyć funkcję i zmieniać tryby istniejących par przez pierwszy klawisz każdej pary. Nie przypisuje nowych par. Nieznane tryby i Key Guard pozostają zachowane.

Odczyt wymaga zgodnego interfejsu HID FFC0:1 i rozmiarów raportów. Sterownik składa 25 fragmentów profilu i sprawdza jego format (4–8) oraz CRC. Przed wysłaniem zmian ponownie odczytuje wzorzec. Inny model, zmieniona suma kontrolna lub uszkodzone dane blokują operację.

Warianty przewodowe zwalniają OLED po zakończeniu wyświetlania. Wersja Wireless stosuje osobne polecenia inicjalizacji i RGB również na kablu. Po zakończeniu przestaje wysyłać klatki. Powrót do poprzedniego efektu na Wireless wymaga potwierdzenia protokołu.

## Weryfikacja

Testy symulacyjne obejmują składanie profilu, błędne CRC, nieaktualny wzorzec, modele i zakresy ustawień, ochronę trybów, pakowanie OLED, zwolnienie ekranu oraz klatki RGB. Nie przeprowadzono nowych testów fizycznych.

Materiały o protokole obejmują [OpenMouse](https://github.com/OpenMouse-Project/keyboard-protocol/blob/main/docs/steelseries-support.md), [opis komunikacji GG](https://github.com/Ven0m0/steelseriesgg-rs/blob/main/docs/development/apex-pro-tkl-2023-gg-capture.md) i [dokumentację zmian Wireless w OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/merge_requests/3237). Implementacja korzysta z istniejącej mapy czujników SteelNGine.
