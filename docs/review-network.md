# LumiNgine na Windows

LumiNgine steruje lampami i paskami w sieci domowej: WLED, E1.31, Govee, Nanoleaf i Philips Hue. Rozmawia tylko z tymi, które użytkownik dodał, i bez chmury producentów.

**Nic z tej listy nie było jeszcze sprawdzone na sprzęcie.** Bajty pochodzą z opisów poniżej, a testy sprawdzają je na gniazdach w obrębie jednego komputera.

## Co działa

| Lampy | Jak je dodać | Kolory | Po oddaniu świateł |
| --- | --- | --- | --- |
| WLED | szukanie albo adres | DDP, każda dioda, do 30 klatek na sekundę | wraca efekt WLED |
| E1.31 (sACN) | adres albo cała sieć, universe, kanał, liczba diod, kolejność kolorów, priorytet | każda dioda, do 30 klatek na sekundę | trzy pakiety „koniec nadawania”, dalej decyduje sterownik |
| Govee, jeden kolor | szukanie albo adres, po włączeniu „LAN Control” | cała lampa, do 10 klatek na sekundę | wraca kolor lub biel sprzed przejęcia, ale nie scena |
| Govee, odcinki | jak wyżej i liczba odcinków w ustawieniach lampy | każdy odcinek, do 20 klatek na sekundę | lampa sama wraca do swojej sceny |
| Nanoleaf Light Panels, Canvas, Shapes, Elements, Lines | szukanie albo adres, potem przycisk zasilania | każdy panel w swoim miejscu na ścianie, 10 klatek na sekundę | wraca poprzedni efekt, kolor albo biel |
| Philips Hue | szukanie, potem przycisk na mostku i wybór strefy rozrywki | każda lampa ze strefy | opis w [hue.md](protocols/hue.md) |

Lampa, która była wyłączona, po oddaniu świateł znów gaśnie (WLED, Govee, Nanoleaf). Jasności ustawionej w lampie program nie zmienia.

## Sieć

- Wykrywanie sprzętu czyta tylko zapisaną listę. Szukanie rusza dopiero po kliknięciu i trwa około trzech sekund.
- Szukanie przyjmuje wyłącznie adresy prywatne, lokalne i własne. Inny adres trzeba wpisać ręcznie.
- Ponowne szukanie odświeża adres, liczbę diod i układ dodanych lamp. Nazwa zostaje.
- HTTP nie idzie za przekierowaniami ani przez serwer pośredniczący, czeka 1,2 sekundy i czyta najwyżej 256 kB.
- Hub podaje każdą klatkę raz. Osobny wątek powtarza ją dwa razy od razu, a potem co sekundę, bo UDP gubi pakiety, a WLED po 2,5 sekundy ciszy wraca do swojego efektu.
- Gdy w Nanoleafie ktoś wybierze efekt w aplikacji, program ustępuje, dopóki użytkownik nie zmieni czegoś w NGineHub. WLED ma do tego własny przełącznik w swojej aplikacji.

## Gdy lampa nie świeci

Strona podaje powód z ostatniej próby i mówi, co zrobić. Próba, która się uda, usuwa komunikat.

| Powód | Co zobaczy użytkownik |
| --- | --- |
| Brak odpowiedzi | prośba o sprawdzenie zasilania albo ponowne szukanie |
| Mostek lub panele nie przyjmują klucza | przycisk „Połącz” przy lampie, a mostek zostaje na liście |
| Strefę Hue usunięto | prośba o usunięcie jej z programu |
| Strefą Hue steruje inny program | prośba o wyłączenie w nim synchronizacji, program próbuje sam co najwyżej co dwie minuty |

E1.31 niczego nie potwierdza, a milczenie WLED i zwykłych lamp Govee widać dopiero przy następnym łączeniu.

## Zapis

Lista leży w `%LOCALAPPDATA%\NGineHub\network.json`. Uszkodzony plik jest błędem, który widać na stronie, i program go nie nadpisuje. Klucze do Nanoleafa i Hue szyfruje Windows dla bieżącego konta (DPAPI). Nie trafiają do komunikatów ani błędów. Klucz mostka Hue znika razem z ostatnią jego strefą.

Usunięcie lampy nie kasuje klucza w samym urządzeniu. Zrobisz to w aplikacji producenta.

## Szczegóły protokołów

- **WLED**: opis z `/json/info`, kluczem jest adres MAC. Jeden pakiet DDP ma do 480 diod, a znacznik „pokaż” dostaje tylko ostatni. Paski RGBW też dostają RGB: biel liczy WLED według własnego ustawienia. Powyżej 512 punktów sąsiednie diody dostają wspólny kolor. Matryca zachowuje oba wymiary.
- **E1.31**: pełne 512 kanałów, dioda nigdy nie dzieli się między universe. Kolejne universe zaczynają się od kanału 1, tak samo liczy WLED. Synchronizacji universe nie ma.
- **Govee**: odpowiedzi przychodzą zawsze na port 4002, więc naraz może z niego korzystać jeden program. Gdy port jest zajęty, kolory działają, ale program nie zna stanu sprzed przejęcia i go nie przywróci.
- **Nanoleaf**: druga wersja protokołu na porcie 60222, a w modelu NL22 pierwsza. Moduł dźwięku, sterownik i złącza nie dostają kolorów.

## Czego nie ma

| Co | Powód |
| --- | --- |
| Nanoleaf Essentials | nie podają układu paneli i nie mają tego strumienia |
| Liczba odcinków Govee odczytana z lampy | lampa jej nie podaje |
| Kanały RGBW w E1.31 | brak zgody co do liczenia bieli |
| Adresy IPv6 `fe80::` z numerem karty | formularz ich nie przyjmuje |

## Czego nie wiadomo

- Które modele Govee znają tryb odcinków. Producent go nie opisuje. LedFx i OpenRGB wysyłają te same bajty, ale tylko dla części modeli wiadomo, że działa.
- Jak lampy Govee pokazują czerń wysłaną zwykłym poleceniem koloru i ile poleceń na sekundę znoszą. Producent nie podaje limitu.
- W którą stronę liczy się obrót układu Nanoleafa. Mówi o tym jedno źródło, openHAB. Pomyłka obróci efekt, ale niczego nie zepsuje.
- Ile klatek na sekundę zaleca Nanoleaf. Strona z dokumentacją odmawia dostępu, więc 10 wynika z najkrótszego przejścia, 100 ms, i z uwagi autora nanoleaf-api, że Shapes gubią szybsze niż co 50 ms.
- Czy Windows zapyta o zaporę. Zależy to od ustawień sieci.

## Źródła

Z tych miejsc pochodzą fakty o protokołach. Kodu nie kopiowaliśmy.

- [WLED](https://github.com/wled/WLED), odbiór DDP i E1.31, `/json/info`, wyjście z trybu na żywo.
- [Opis DDP](http://www.3waylabs.com/ddp/).
- [ETC sACN](https://github.com/ETCLabs/sACN) i [sacn dla Node](https://www.npmjs.com/package/sacn), pola pakietu, znacznik końca i powtarzanie. Tekstu normy ANSI E1.31 nie udało się pobrać.
- [Przewodnik Govee](https://app-h5.govee.com/user-manual/wlan-guide), czytany przez opis w [govee2mqtt](https://github.com/wez/govee2mqtt), bo strona wymaga przeglądarki.
- [LedFx](https://github.com/LedFx/LedFx), odcinki Govee i strumień Nanoleafa.
- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), sterowniki Govee i Nanoleaf.
- [openHAB](https://github.com/openhab/openhab-addons), rodzaje i obrót paneli Nanoleaf.
- [aionanoleaf](https://github.com/milanmeu/aionanoleaf) i [nanoleaf-api](https://github.com/rowak/nanoleaf-api), parowanie, stan i tempo Nanoleafa.

Testy uruchomisz poleceniem `cargo test --locked -p network --lib`.
