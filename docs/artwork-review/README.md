# Przegląd ilustracji urządzeń w NGineHub 0.4.5

![Przykłady ilustracji w wersji 0.4.5](../images/devices-0.4.5.png)

[Indeks grafik](../device-artwork.csv) łączy 1693 nazwy z 1696 wpisami według rodzaju urządzenia. Każdy z 552 rysunków w indeksie ma poniżej jeden wpis z modelem odniesienia i materiałami do porównania. Aby sprawdzić inne urządzenie korzystające z tego samego rysunku, odszukaj nazwę modelu w indeksie, a następnie nazwę pliku SVG w odpowiednim raporcie.

| Grupa | Wpisy w indeksie | Rysunki | Odsyłacze do materiałów |
| --- | ---: | ---: | ---: |
| [Myszy, stacje i odbiorniki](mice.md) | 600 | 140 | 840 |
| [Klawiatury i panele klawiszy](keys.md) | 563 | 181 | 1086 |
| [Słuchawki, mikrofony i głośniki](audio.md) | 277 | 108 | 644 |
| [Kierownice, podkładki, podzespoły i akcesoria](desk.md) | 256 | 123 | 738 |
| **Razem** | **1696** | **552** | **3308** |

## Jak czytać wyniki

Pierwszeństwo miał rzut zgodny z ilustracją w aplikacji. Inne perspektywy pomagały ocenić profil, położenie złączy, mocowanie części, liczbę przycisków i odmianę obudowy. Wspólny rysunek sprawdzano na przykładzie urządzenia wymienionego w tabeli. Pozostałe warianty mogą mieć inny układ elementów.

Dla 551 rysunków podano po sześć odsyłaczy. Są wśród nich fotografie producentów i użytkowników, zdjęcia recenzentów, wizualizacje katalogowe i materiały pomocnicze. Niektóre przedstawiają podobną wersję lub powtarzają kadr. W szczególności nie udało się potwierdzić kompletów zdjęć klawiatur ALU104, ALU85A i Falchion Ace TKL HE Wireless. Cztery fotografie HX88 pokazują rozpakowywanie. Dla etui ROG Cetra True Wireless II OLED dostępne były tylko dwa ujęcia przedpremierowe.

Sprawdzono duży podgląd i miniaturę, a dla klawiatur również nakładkę klawiszy, jeśli dany model jej używa. Na ilustracjach pozostawiono neutralne wykończenie i monogram NG. Aplikacja sama nakłada światło i oznaczenia. Pliki SVG są lokalne. Aplikacja nie pobiera zdjęć ani nie wysyła zapytań do źródeł z tabel.

[Wykaz obsługi sprzętu](../../checked.md) opisuje osobno potwierdzone funkcje i ograniczenia. Dziesięć ogólnych ikon zastępczych i niewykorzystany w indeksie rysunek `wing-switch.svg` sprawdzono przy renderowaniu, bez przypisywania im konkretnego produktu.

## Dodane po wydaniu 0.4.5

Liczby powyżej opisują przegląd wersji 0.4.5. Te rysunki powstały później, od razu dla konkretnych modeli.

| Model i plik SVG | Materiały porównawcze | Obserwacja i decyzja |
| --- | --- | --- |
| [MSI VERSA PRO WIRELESS](../../core/ui/art/mice/diagonal-strip.svg) | [karta katalogowa z rzutem z góry](https://storage-asset.msi.com/datasheet/gd/de/VERSA-PRO-WIRELESS-plus-MOUSE-DOCK-PRO.pdf) [skos](https://storage-asset.msi.com/global/picture/product/product_1745891188038c32fbfd7392f1577bd4657fd8ae99.webp) [przód](https://storage-asset.msi.com/global/picture/product/product_175980228564705d7fc6c4433c2ac310155a4660f4.webp) | Obrys i podziały zdjęto z rzutu z góry. Metalowy klawisz przy lewym przycisku, ukośny szew i ścięty przycisk za rolką są w swoich miejscach. Przycisk snajperski leży na boku i nie jest widoczny z góry, więc jego znacznik stoi przy krawędzi. |
| [MSI MOUSE DOCK PRO](../../core/ui/art/desk/slope-dock.svg) | [sama stacja](https://storage-asset.msi.com/global/picture/product/product_17598022850ed942c903439476cdb70bc3c1e3d2df.webp) [z myszą](https://storage-asset.msi.com/global/picture/product/product_175980228564705d7fc6c4433c2ac310155a4660f4.webp) | Skos, bo z góry stację zasłania mysz. Wycięcie na przód myszy, cztery rzędy prześwitów i przewód w oplocie. |
| [SPC Gear GK550 Omnis](../../core/ui/art/keys/full-notch-rest.svg) | [z podpórką](https://tech-legend.com/wp-content/uploads/2020/06/IMG_9120-scaled.jpg) [bez podpórki](https://tech-legend.com/wp-content/uploads/2020/06/IMG_9119-scaled.jpg) [wrąb u góry](https://tech-legend.com/wp-content/uploads/2020/06/IMG_9140-scaled.jpg) [wrąb u dołu](https://tech-legend.com/wp-content/uploads/2020/06/IMG_9139-scaled.jpg) [odczepiona podpórka](https://www.tabletowo.pl/wp-content/uploads/2020/02/SPC-Gear-GK550-Omnis-3.jpg) | Podpórka na magnesach jest w zestawie i ma szerokość klawiatury. Proporcje policzono po usunięciu perspektywy, według rozstawu klawiszy. |
| [SPC Gear SM950](../../core/ui/art/audio/spider-arm.svg) | [w koszyku](https://pics.computerbase.de/9/7/3/0/0-e0b0b607ddae7047/2-1080.95ab7566.jpg) [gumki koszyka](https://pics.computerbase.de/9/7/3/0/0-e0b0b607ddae7047/23-1080.1c7d5a07.jpg) [sam mikrofon](https://basic-tutorials.de/wp-content/uploads/2020/09/SPC-Gear_SM950-7-scaled.jpg) | Wersja z ramieniem. Czerwony pierścień jest cechą modelu, a przycisk wyciszenia leży na górze. Znak na korpusie zasłania koszyk, więc go nie ma. |
