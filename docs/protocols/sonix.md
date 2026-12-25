# Klawiatury na platformie SONiX

Z tego protokołu korzystają [NubiNgine](../review-nubi.md) i część klawiatur w [DarkNgine](../review-dark.md). Kod jest w [sonix.rs](../../core/runtime/src/protocols/sonix.rs).

Opis powstał z publicznych skryptów konfiguratorów [web.nubi.gg](https://web.nubi.gg) i [app.darkproject.eu](https://app.darkproject.eu). Nie sprawdziliśmy go na fizycznej klawiaturze.

## Rozpoznanie

Jeden numer USB nosi nawet kilkadziesiąt marek. Integracja porównuje więc VID, PID i dokładną nazwę produktu USB. Potem otwiera kolekcje ze stron `FF68`, `FF80`, `FF60`, `FF00`, `FF01` i `FF1B`. Używa pierwszej, która poprawnie odpowie na pytanie o urządzenie.

## Pakiety

Raport nie ma numeru. Długość 32 lub 64 bajty wynika z pierwszej odpowiedzi.

| Bajt | Pytanie | Odpowiedź |
| --- | --- | --- |
| 0 | `AA` | `55` |
| 1 | polecenie | to samo polecenie |
| 2 | liczba bajtów danych | liczba bajtów danych |
| 3–4 | położenie w bloku, od młodszego bajtu | to samo położenie |
| 6 | `1` w ostatnim pakiecie bloku | |
| od 8 | dane | dane |

Każdy pakiet czeka na odpowiedź. Między pytaniem a odpowiedzią mogą przyjść powiadomienia klawiatury, dlatego sprawdzamy oba pierwsze bajty.

## Bloki pamięci

| Blok | Odczyt | Zapis | Rozmiar |
| --- | --- | --- | ---: |
| Informacje | `10` | | 48 |
| Ustawienia | `11` | `21` | 56 |
| Klawisze | `12` | `22` | 512 |
| Podświetlenie | `13` | `23` | 16 |
| Klawisze z Fn | `16` | `26` | 512 |
| Punkt zadziałania i Rapid Trigger | `17` | `27` | 1024 |

`90` wybiera profil, a `0F` z argumentem `FF` przywraca ustawienia fabryczne.

Przy zapisie integracja czyta blok, zmienia wybrane bajty i odsyła całość. Nieznane bajty zostają bez zmian. Na końcu czyta blok ponownie i porównuje wartości. Niezmienionych bloków nie zapisuje.

## Czego integracja nie wysyła

Kody `80`–`88` i `4F` służą do aktualizacji oprogramowania i zmiany numeru seryjnego. W kodzie nie ma sposobu, żeby je wysłać.

## Trwałość

Protokół nie ma osobnego polecenia zapisu. Konfigurator producenta po połączeniu odczytuje wszystkie bloki z klawiatury, z czego wnioskujemy, że zapis jest trwały. Trzeba to jeszcze potwierdzić, odłączając klawiaturę po zapisie.
