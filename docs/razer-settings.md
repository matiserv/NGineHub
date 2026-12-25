# RazeNGine — ustawienia zapisywane w sprzęcie

Karta urządzenia sama odczytuje jego ustawienia. Zmiana w panelu pozostaje podglądem, dopóki nie klikniesz **Zapisz w urządzeniu**. Program wysyła wtedy tylko to, co się zmieniło, i ponownie odczytuje sprzęt. Po zapisie ustawienia działają bez NGineHub, także na innym komputerze.

Każde podłączone urządzenie ma jeden panel. Dwa egzemplarze tego samego modelu mają osobne panele, a polecenia trafiają tylko do wybranej sztuki.

Zamknij Synapse przed pierwszym odczytem. Gdy panel zgłosi nieoczekiwaną odpowiedź, wstrzymaj wspólne RGB i odczytaj ustawienia ponownie, ponieważ podświetlenie korzysta z tego samego połączenia.

## Co zostaje w urządzeniu

| Ustawienie | Trwałość |
|---|---|
| Czułość i poziomy DPI | Zapis w pamięci myszy |
| Efekt, kolory i jasność | Zapis w pamięci urządzenia |
| Przyciski, rolka | Zapis w pamięci myszy |
| Uśpienie i próg baterii | Urządzenie przechowuje wartość, ale protokół nie ma osobnego polecenia trwałego zapisu |
| Odpytywanie 2000–8000 Hz oraz 009E | Osobny zapis w pamięci po sprawdzeniu nowej wartości |
| Odpytywanie pozostałych modeli | Źródła nie potwierdzają trwałości. Panel ostrzega o tym przy zapisie |
| Tryb gry | Zapis w pamięci. Wyjątkiem są Huntsman V2 i V2 TKL (026B, 026C), które zapominają go po odłączeniu |

Wspólne RGB i animacje z programu nie zapisują niczego w urządzeniu.

## Zakres

Ustawienia ma 220 z 342 identyfikatorów w [katalogu](../integrations/razer/src/catalog.rs). Wersje przewodowe i odbiorniki liczymy osobno.

| Funkcja | Liczba identyfikatorów |
|---|---:|
| Bieżąca czułość | 109 |
| Poziomy DPI | 75 |
| Częstotliwość odpytywania | 129, w tym 11 z trwałym zapisem |
| Podświetlenie w pamięci | 138, w tym 15 z odczytem efektu |
| Tryb gry | 71 |
| Stan baterii | 90 |
| Czas do uśpienia | 76 |
| Próg ostrzeżenia o baterii | 76 |
| Tryb, przyspieszenie i automatyka rolki | 8 |
| Przypisania przycisków | 6 |

Model bez ustawień jest tylko rozpoznawany i program niczego do niego nie wysyła.

### Myszy

| PID | Model | Maks. DPI | Poziomy | Maks. Hz | Światło | Zasilanie | Inne |
|---|---|---:|---|---:|---|---|---|
| 0015 | Naga | — | — | 1000 | — | — | — |
| 001F | Naga Epic | — | — | 1000 | — | stan, uśpienie, próg | — |
| 0020 | Abyssus 1800 | — | — | 1000 | — | — | — |
| 0024 | Mamba 2012 (kabel) | 6 400 | — | 1000 | — | stan, uśpienie, próg | — |
| 0025 | Mamba 2012 (odbiornik) | 6 400 | — | 1000 | — | stan, uśpienie, próg | — |
| 002E | Naga 2012 | — | — | 1000 | — | — | — |
| 002F | Imperator 2012 | 6 400 | — | 1000 | — | — | — |
| 0032 | Ouroboros | 8 200 | — | 1000 | — | stan, uśpienie, próg | — |
| 0034 | Taipan | 8 200 | — | 1000 | — | — | — |
| 0036 | Naga Hex (Red) | — | — | 1000 | — | — | — |
| 0037 | DeathAdder 2013 | — | — | 1000 | — | — | — |
| 0038 | DeathAdder 1800 | — | — | 1000 | — | — | — |
| 0039 | Orochi 2013 | 6 400 | — | 1000 | — | — | — |
| 003E | Naga Epic Chroma | 8 200 | — | 1000 | — | stan, uśpienie, próg | — |
| 003F | Naga Epic Chroma (Dock) | 8 200 | — | 1000 | — | stan, uśpienie, próg | — |
| 0040 | Naga 2014 | 8 200 | — | 1000 | — | — | — |
| 0041 | Naga Hex | — | — | 1000 | — | — | — |
| 0042 | Abyssus 2014 | — | — | 1000 | — | — | — |
| 0043 | DeathAdder Chroma | 10 000 | — | 1000 | — | — | — |
| 0044 | Mamba 2015 (kabel) | 16 000 | — | 1000 | — | stan, uśpienie, próg | — |
| 0045 | Mamba 2015 (odbiornik) | 16 000 | — | 1000 | — | stan, uśpienie, próg | — |
| 0046 | Mamba Tournament Edition | 16 000 | — | — | — | — | — |
| 0048 | Orochi | 8 200 | — | 1000 | — | uśpienie, próg | — |
| 004C | Diamondback | 16 000 | — | — | — | — | — |
| 004F | DeathAdder 2000 | 2 000 | — | 1000 | — | — | — |
| 0050 | Naga Hex V2 | 16 000 | — | 1000 | — | — | — |
| 0053 | Naga Chroma | 16 000 | — | 1000 | — | — | — |
| 0054 | DeathAdder 3500 | 3 500 | — | 1000 | — | — | — |
| 0059 | Lancehead 2017 (kabel) | 16 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 005A | Lancehead 2017 (odbiornik) | 16 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 005B | Abyssus V2 | 5 000 | — | 1000 | — | — | — |
| 005C | DeathAdder Elite | 16 000 | — | 1000 | efekt i jasność | — | — |
| 005E | Abyssus 2000 | 2 000 | — | 1000 | — | — | — |
| 005F | DeathAdder 2000 | 2 000 | — | 1000 | — | — | — |
| 0060 | Lancehead Tournament Edition | 16 000 | tak | 1000 | efekt z odczytem i jasność | — | — |
| 0062 | Atheris | 7 200 | tak | 1000 | — | stan, uśpienie, próg | — |
| 0064 | Basilisk | 16 000 | — | 1000 | efekt z odczytem i jasność | — | — |
| 0065 | Basilisk Essential | 6 400 | tak | 1000 | efekt i jasność | — | — |
| 0067 | Naga Trinity | 16 000 | — | 1000 | — | — | — |
| 006A | Abyssus Elite D.Va Edition | 7 200 | — | 1000 | efekt i jasność | — | — |
| 006B | Abyssus Essential | 7 200 | — | 1000 | efekt i jasność | — | — |
| 006C | Mamba Elite | 16 000 | — | 1000 | efekt i jasność | — | — |
| 006E | DeathAdder Essential | 6 400 | — | 1000 | efekt i jasność | — | — |
| 006F | Lancehead 2019 (odbiornik) | 16 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 0070 | Lancehead 2019 (kabel) | 16 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 0071 | DeathAdder Essential White Edition | 6 400 | — | 1000 | efekt i jasność | — | — |
| 0072 | Mamba 2018 (odbiornik) | 16 000 | — | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 0073 | Mamba 2018 (kabel) | 16 000 | — | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 0077 | Pro Click | 16 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 0078 | Viper | 16 000 | tak | 1000 | efekt i jasność | — | — |
| 007A | Viper Ultimate (kabel) | 20 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 007B | Viper Ultimate (odbiornik) | 20 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 007C | DeathAdder V2 Pro (kabel) | 20 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 007D | DeathAdder V2 Pro (odbiornik) | 20 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 0080 | Pro Click | 16 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 0083 | Basilisk X HyperSpeed | 16 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 0084 | DeathAdder V2 | 20 000 | — | 1000 | efekt i jasność | — | — |
| 0085 | Basilisk V2 | 20 000 | — | 1000 | efekt i jasność | — | — |
| 0086 | Basilisk Ultimate (kabel) | 20 000 | — | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 0088 | Basilisk Ultimate (odbiornik) | 20 000 | — | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 008A | Viper Mini | 8 500 | tak | 1000 | efekt i jasność | — | — |
| 008C | DeathAdder V2 Mini | 8 500 | tak | 1000 | efekt i jasność | — | — |
| 008D | Naga Left Handed | 20 000 | — | 1000 | efekt i jasność | — | — |
| 008F | Naga Pro (kabel) | 20 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 0090 | Naga Pro (odbiornik) | 20 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 0091 | Viper 8kHz | 20 000 | tak | 8000 | efekt i jasność | — | — |
| 0094 | Orochi V2 | 18 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 0095 | Orochi V2 (Bluetooth) | 18 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 0096 | Naga X | 18 000 | tak | 1000 | efekt i jasność | — | — |
| 0098 | DeathAdder Essential V2 | 6 400 | — | 1000 | efekt i jasność | — | — |
| 0099 | Basilisk V3 | 26 000 | tak | 1000 | efekt i jasność | — | rolka |
| 009A | Pro Click Mini | 12 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 009C | DeathAdder V2 X HyperSpeed | 14 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 009E | Viper Mini Signature Edition | 30 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 009F | Viper Mini Signature Edition | 30 000 | tak | 8000 | — | stan, uśpienie, próg | — |
| 00A1 | DeathAdder V2 Lite | 8 500 | tak | 1000 | efekt i jasność | — | — |
| 00A3 | Cobra | 8 500 | tak | 1000 | efekt i jasność | — | — |
| 00A5 | Viper V2 Pro | 30 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00A6 | Viper V2 Pro | 30 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00A7 | Naga Pro V2 (kabel) | 30 000 | tak | 1000 | efekt z odczytem i jasność | stan, uśpienie, próg | — |
| 00A8 | Naga Pro V2 (odbiornik) | 30 000 | tak | 1000 | efekt z odczytem i jasność | stan, uśpienie, próg | przyciski |
| 00AA | Basilisk V3 Pro (kabel) | 30 000 | tak | 1000 | efekt z odczytem i jasność | stan, uśpienie, próg | rolka, przyciski |
| 00AB | Basilisk V3 Pro (odbiornik) | 30 000 | tak | 1000 | efekt z odczytem i jasność | stan, uśpienie, próg | rolka, przyciski |
| 00AF | Cobra Pro (kabel) | 30 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 00B0 | Cobra Pro (odbiornik) | 30 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 00B2 | DeathAdder V3 | 30 000 | tak | 8000 | — | — | — |
| 00B3 | HyperPolling Wireless Dongle | 30 000 | tak | 8000 | — | stan, uśpienie, próg | — |
| 00B4 | Naga V2 HyperSpeed | 30 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00B6 | DeathAdder V3 Pro | 30 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00B7 | DeathAdder V3 Pro | 30 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00B8 | Viper V3 HyperSpeed | 30 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00B9 | Basilisk V3 X HyperSpeed | 18 000 | tak | 1000 | efekt z odczytem i jasność | stan, uśpienie, próg | przyciski |
| 00BE | DeathAdder V4 Pro | 45 000 | tak | 8000 | — | stan, uśpienie, próg | — |
| 00BF | DeathAdder V4 Pro | 45 000 | tak | 8000 | — | stan, uśpienie, próg | — |
| 00C0 | Viper V3 Pro | 35 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00C1 | Viper V3 Pro | 35 000 | tak | 8000 | — | stan, uśpienie, próg | — |
| 00C2 | DeathAdder V3 Pro | 30 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00C3 | DeathAdder V3 Pro | 30 000 | tak | 8000 | — | stan, uśpienie, próg | — |
| 00C4 | DeathAdder V3 HyperSpeed | 26 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00C5 | DeathAdder V3 HyperSpeed | 26 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00C7 | Pro Click V2 Vertical Edition | 30 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 00C8 | Pro Click V2 Vertical Edition | 30 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 00CB | Basilisk V3 35K | 35 000 | tak | 1000 | efekt z odczytem i jasność | — | rolka, przyciski |
| 00CC | Basilisk V3 Pro 35K (kabel) | 35 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | rolka |
| 00CD | Basilisk V3 Pro 35K (odbiornik) | 35 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | rolka |
| 00D0 | Pro Click V2 | 30 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 00D1 | Pro Click V2 | 30 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 00D3 | Basilisk Mobile | 18 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00D4 | Basilisk Mobile | 18 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00D6 | Basilisk V3 Pro 35K Phantom Green (kabel) | 35 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | rolka |
| 00D7 | Basilisk V3 Pro 35K Phantom Green (odbiornik) | 35 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | rolka |
| 00DA | Cobra HyperSpeed (kabel) | 26 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 00DB | Cobra HyperSpeed (odbiornik) | 26 000 | tak | 1000 | efekt i jasność | stan, uśpienie, próg | — |
| 00DE | Viper V3 Pro SE (kabel) | 35 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00DF | Viper V3 Pro SE (odbiornik) | 35 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00E0 | Orochi V2 (2026) | 18 000 | tak | 1000 | — | stan, uśpienie, próg | — |
| 00E5 | Viper V4 Pro (kabel) | 50 000 | tak | 8000 | — | stan, uśpienie, próg | — |
| 00E6 | Viper V4 Pro (odbiornik) | 50 000 | tak | 8000 | — | stan, uśpienie, próg | — |
| 00E7 | Naga Pro V3 (kabel) | 50 000 | tak | 1000 | efekt z odczytem i jasność | stan, uśpienie | — |
| 00E8 | Naga Pro V3 (odbiornik) | 50 000 | tak | 1000 | efekt z odczytem i jasność | stan, uśpienie | przyciski |
| 00EA | Basilisk V4 HyperSpeed (odbiornik) | 32 000 | tak | 1000 | efekt z odczytem i jasność | stan, uśpienie, próg | — |
| 00EB | Basilisk V4 HyperSpeed (kabel) | 32 000 | tak | 1000 | efekt z odczytem i jasność | stan, uśpienie, próg | — |

W kolumnie Zasilanie „stan” to procent baterii, a „próg” to poziom, od którego mysz ostrzega o rozładowaniu.

### Pozostałe urządzenia

| PID | Model | Maks. Hz | Światło | Bateria | Tryb gry |
|---|---|---:|---|---|---|
| 0068 | Firefly Hyperflux | — | efekt i jasność | — | — |
| 007E | Mouse Dock Chroma | — | efekt i jasność | — | — |
| 00A4 | Mouse Dock Pro | — | efekt z odczytem i jasność | — | — |
| 00F1 | Mouse Dock V2 Pro | — | efekt i jasność | — | — |
| 010D | BlackWidow Ultimate 2012 | — | — | — | tak |
| 010E | BlackWidow Stealth Edition | — | — | — | tak |
| 010F | Anansi | — | — | — | tak |
| 0118 | DeathStalker (Essential) | — | — | — | tak |
| 011A | BlackWidow Ultimate 2013 | — | — | — | tak |
| 011B | BlackWidow Stealth | — | — | — | tak |
| 011C | BlackWidow Tournament Edition 2014 | — | — | — | tak |
| 0202 | DeathStalker Expert | — | — | — | tak |
| 0203 | BlackWidow Chroma | — | — | — | tak |
| 0204 | DeathStalker Chroma | — | — | — | tak |
| 0209 | BlackWidow Chroma Tournament Edition | — | — | — | tak |
| 0211 | BlackWidow Overwatch | — | — | — | tak |
| 0214 | BlackWidow Ultimate 2016 | — | — | — | tak |
| 0216 | BlackWidow X Chroma | — | — | — | tak |
| 0217 | BlackWidow X Ultimate | — | — | — | tak |
| 021A | BlackWidow X Chroma Tournament Edition | — | — | — | tak |
| 021E | Ornata Chroma | — | efekt i jasność | — | tak |
| 021F | Ornata | — | efekt i jasność | — | tak |
| 0221 | BlackWidow Chroma V2 | — | — | — | tak |
| 0226 | Huntsman Elite | — | efekt i jasność | — | tak |
| 0227 | Huntsman | — | efekt i jasność | — | tak |
| 0228 | BlackWidow Elite | — | efekt i jasność | — | tak |
| 022A | Cynosa Chroma | — | efekt i jasność | — | tak |
| 022B | Tartarus V2 | — | efekt i jasność | — | tak |
| 022C | Cynosa Chroma Pro | — | efekt i jasność | — | tak |
| 0235 | BlackWidow Lite | — | efekt i jasność | — | tak |
| 0237 | BlackWidow Essential | — | efekt i jasność | — | tak |
| 023F | Cynosa Lite | — | efekt i jasność | — | tak |
| 0241 | BlackWidow 2019 | — | efekt i jasność | — | tak |
| 0243 | Huntsman Tournament Edition | — | efekt i jasność | — | tak |
| 0244 | Tartarus Pro | — | efekt z odczytem i jasność | — | — |
| 024E | BlackWidow V3 | — | efekt i jasność | — | tak |
| 0257 | Huntsman Mini | — | efekt z odczytem i jasność | — | tak |
| 0258 | BlackWidow V3 Mini (kabel) | — | efekt i jasność | tak | tak |
| 025A | BlackWidow V3 Pro (kabel) | — | efekt i jasność | tak | tak |
| 025C | BlackWidow V3 Pro (odbiornik) | — | efekt i jasność | tak | tak |
| 025D | Ornata Chroma V2 | — | efekt i jasność | — | tak |
| 025E | Cynosa Chroma V2 | — | efekt i jasność | — | tak |
| 0266 | Huntsman V2 Analog | — | efekt | — | tak |
| 0269 | Huntsman Mini (JP) | — | efekt i jasność | — | tak |
| 026B | Huntsman V2 TKL | 8000 | efekt i jasność | — | tak |
| 026C | Huntsman V2 | 8000 | efekt i jasność | — | tak |
| 0271 | BlackWidow V3 Mini (odbiornik) | — | efekt i jasność | tak | tak |
| 0282 | Huntsman Mini Analog | — | efekt | — | tak |
| 0287 | BlackWidow V4 | 8000 | efekt i jasność | — | tak |
| 028D | BlackWidow V4 Pro | 8000 | efekt i jasność | — | tak |
| 028F | Ornata V3 | — | efekt i jasność | — | tak |
| 0290 | DeathStalker V2 Pro (odbiornik) | — | efekt i jasność | tak | tak |
| 0292 | DeathStalker V2 Pro (kabel) | — | efekt i jasność | tak | tak |
| 0293 | BlackWidow V4 X | — | efekt i jasność | — | tak |
| 0294 | Ornata V3 X | — | efekt i jasność | — | tak |
| 0295 | DeathStalker V2 | — | efekt i jasność | — | tak |
| 0296 | DeathStalker V2 Pro TKL (odbiornik) | — | efekt i jasność | tak | tak |
| 0298 | DeathStalker V2 Pro TKL (kabel) | — | efekt i jasność | tak | tak |
| 02A1 | Ornata V3 Rev2 | — | efekt i jasność | — | tak |
| 02A2 | Ornata V3 X Rev2 | — | efekt i jasność | — | tak |
| 02A3 | Ornata V3 TKL | — | efekt i jasność | — | tak |
| 02A5 | BlackWidow V4 75% (kabel) | 8000 | efekt i jasność | — | tak |
| 02A6 | Huntsman V3 Pro | — | efekt | — | tak |
| 02A7 | Huntsman V3 Pro TKL White | — | efekt i jasność | — | tak |
| 02B0 | Huntsman V3 Pro Mini | — | efekt | — | tak |
| 02B9 | BlackWidow V4 Mini Hyperspeed | — | efekt i jasność | tak | tak |
| 02BA | BlackWidow V4 Mini Hyperspeed | — | efekt i jasność | tak | tak |
| 02CD | Joro | — | efekt i jasność | tak | tak |
| 02CF | Huntsman V3 Pro 8KHz | — | efekt | — | tak |
| 02D2 | BlackWidow V4 Low Profile TKL (odbiornik) | 1000 | efekt i jasność | tak | tak |
| 02D4 | BlackWidow V4 Low Profile TKL (kabel) | 1000 | efekt i jasność | tak | tak |
| 02D5 | BlackWidow V4 TKL (odbiornik) | 1000 | efekt i jasność | tak | tak |
| 02D7 | BlackWidow V4 TKL (kabel) | 1000 | efekt i jasność | tak | tak |
| 02E3 | Reclusa X Mini 65% | — | efekt i jasność | — | tak |
| 02EA | Huntsman V3 HE Magnetic TKL 8KHz | — | efekt | — | tak |
| 0517 | Nommo Chroma | — | efekt i jasność | — | — |
| 0518 | Nommo Pro | — | efekt i jasność | — | — |
| 0A24 | BlackWidow V3 TKL | — | efekt i jasność | — | tak |
| 0C01 | Goliathus | — | efekt i jasność | — | — |
| 0C02 | Goliathus Extended | — | efekt i jasność | — | — |
| 0C04 | Firefly V2 | — | efekt i jasność | — | — |
| 0C05 | Strider Chroma | — | efekt i jasność | — | — |
| 0C06 | Goliathus Chroma 3XL | — | efekt i jasność | — | — |
| 0C08 | Firefly V2 Pro | — | efekt i jasność | — | — |
| 0F08 | Base Station Chroma | — | efekt i jasność | — | — |
| 0F09 | Chroma HDK | — | efekt i jasność | — | — |
| 0F0D | Laptop Stand Chroma | — | efekt i jasność | — | — |
| 0F12 | Raptor 27 | — | efekt i jasność | — | — |
| 0F13 | Lian Li O11 Dynamic | — | efekt i jasność | — | — |
| 0F17 | Tomahawk ATX | — | efekt i jasność | — | — |
| 0F19 | Kraken Kitty Edition | — | efekt i jasność | — | — |
| 0F1A | Core X | — | efekt i jasność | — | — |
| 0F1D | Mouse Bungee V3 Chroma | — | efekt i jasność | — | — |
| 0F1F | Chroma Addressable RGB Controller | — | efekt i jasność | — | — |
| 0F20 | Base Station V2 Chroma | — | efekt i jasność | — | — |
| 0F26 | Charging Pad Chroma | — | efekt i jasność | — | — |
| 0F28 | Raptor 27 (165 Hz) | — | efekt i jasność | — | — |
| 0F2B | Laptop Stand Chroma V2 | — | efekt i jasność | — | — |

## Czułość i odpytywanie

Osie X i Y ustawisz osobno, od 100 DPI co 50 DPI. Gdy mysz ma tabelę poziomów, panel pokazuje wszystkie jej pozycje i wybór aktywnej. Zapis zachowuje ich liczbę i numery nadane przez mysz. Zmiana aktywnego poziomu ustawia od razu także bieżącą czułość. Tabeli z nieznanymi danymi nie edytujemy. Panel pokazuje wtedy samą bieżącą czułość. Basilisk V3 Pro i V4 HyperSpeed wymagają kompletu pięciu poziomów.

DeathAdder V3 Pro ma limit [30 000 DPI ze specyfikacji Razer](https://mysupport.razer.com/app/answers/detail/a_id/20273). Basilisk V4 HyperSpeed ograniczamy do 32 000 DPI, bo wyższych wartości [nie sprawdzono w osi pionowej](https://github.com/gh123man/OpenSnek/blob/main/docs/research/BASILISK_V4_HYPERSPEED_USB.md).

## Podświetlenie

Efekt obejmuje wszystkie strefy urządzenia naraz. Lista zawiera tylko efekty, które źródła przypisują danemu modelowi. Efekt nieznany panelowi, dwukolorowy albo różny w poszczególnych strefach widnieje jako **Inne, z urządzenia** i pozostaje bez zmian, dopóki nie wybierzesz innego.

Większość urządzeń przyjmuje efekt, ale nie potrafi go odczytać. Panel zaznacza to i pokazuje ostatnio zapisaną wartość. Takiego zapisu nie da się potwierdzić odczytem. Odczyt efektu jest opisany dla 0060, 0064, 00A4, 00A7, 00A8, 00AA, 00AB, 00B9, 00CB, 00E7, 00E8, 00EA, 00EB, 0244 i 0257.

- Huntsman V3 Pro TKL, V3 Pro 8KHz i V3 HE (02A7, 02CF, 02EA) zapisują światło w aktywnym profilu, dlatego najpierw pytamy o jego numer.
- Mouse Dock Pro (00A4) odpowiada tylko na transakcję FF.
- Charging Pad Chroma (0F26) przed zapisem wraca z trybu sterowania przez program do własnych efektów.
- Jasności nie ma tam, gdzie źródła odczytują ją innym poleceniem niż zapisują: 0266, 0282, 02A6, 02B0, 02CF, 02EA.
- Starsze klawiatury, Blade, Core i Chroma Mug Holder używają innego formatu efektów. Źródła nie mówią, czy zostaje on w pamięci, więc go nie wysyłamy.

## Dodatkowe przyciski myszy

| Model i PID | Przyciski | Miejsce zapisu |
|---|---|---|
| Basilisk V3 Pro 00AA, 00AB | Kliknięcie rolką, oba boczne, łopatka DPI, przechylenia rolki, przycisk DPI | Aktywny profil |
| Basilisk V3 X HyperSpeed 00B9 | Kliknięcie rolką, oba boczne, Hypershift, przycisk DPI | Pamięć 1 |
| Basilisk V3 35K 00CB | Łopatka DPI | Pamięć 1 |
| Naga V2 Pro 00A8 | Tylny boczny, przechylenie w lewo, przycisk 1 na panelu 12 oraz 4 i 6 na panelu 6 | Profil 1 |
| Naga V3 Pro 00E8 | Kliknięcie rolką, oba boczne, przechylenia i wszystkie przyciski paneli 6 oraz 12 | Profil 1 |

Do przycisku przypiszesz funkcję myszy albo jeden ze 104 klawiszy, w tym F13–F24, razem z Ctrl, Shift, Alt, Win lub AltGr. Na przykład Ctrl+C to klawisz C z wybranym Ctrl. **Fabryczne** przywraca fabryczne bajty, jeśli je znamy.

Makr i nieznanych funkcji nie da się nadpisać. Lewy i prawy przycisk, przełącznik profilu oraz warstwa Hypershift pozostają bez zmian. Panel nie wie, która płytka Naga jest zamontowana, dlatego pokazuje przyciski obu. Gdy mysz Naga ma aktywny inny profil niż pierwszy, przyciski są ukryte. Na Naga V3 Pro pomijamy gniazdo 6A, bo po kilku próbach potrafiło przestać odpowiadać.

## Pamięć myszy Basilisk V3 Pro

Mysz po kablu (00AA) i przez odbiornik (00AB) ma do pięciu profili. Panel zapisuje czułość, przyciski, rolkę i światło w aktywnym. Przełącznik profili pojawia się, gdy nie masz niezapisanych zmian. Numery mogą nie być kolejne, na przykład 1 i 3. Wybór pustego miejsca kończy się komunikatem, a mysz pozostaje na dotychczasowym profilu. Profili nie tworzymy ani nie usuwamy.

## Czego nie zapisujemy

- Korektora, mikrofonu i podświetlenia słuchawek. Nie mamy dla nich sprawdzonego źródła poleceń.
- Punktu zadziałania i Rapid Trigger klawiatur Huntsman.
- Wysokości podniesienia i asymetrii czujnika.
- Kolorów pojedynczych klawiszy i liczby poziomów DPI.
- Parowania odbiorników, przywracania ustawień fabrycznych i firmware.

## Jak działa połączenie

Program wybiera kolekcję HID dokładnie tego egzemplarza USB. Gdy pasuje więcej niż jedna, niczego nie wysyła. Kolekcje ustalają [detektory OpenRGB 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/RazerController/RazerControllerDetect.cpp). Tryb gry klawiatur z takim detektorem idzie przez tę samą kolekcję co ich podświetlenie. Dla pozostałych modeli OpenRazer podaje sam numer interfejsu, więc musi on mieć jedną kolekcję.

Raport Feature nr 0 ma 90 bajtów: stan, numer transakcji, długość, klasę, polecenie, do 80 bajtów danych i sumę kontrolną. Najstarszy bit polecenia oznacza odczyt.

| Ustawienie | Klasa | Odczyt | Zapis | Dane |
|---|---|---|---|---|
| Czułość | 04 | 85 | 05 | Pamięć, X, Y, dwa zera |
| Poziomy DPI | 04 | 86 | 06 | Pamięć, aktywny numer, liczba, pięć pozycji po 7 bajtów |
| Odpytywanie zwykłe | 00 | 85 | 05 | Dzielnik 1000 Hz |
| Odpytywanie rozszerzone | 00 | C0 | 40 | Pamięć 00 lub 01, dzielnik 8000 Hz |
| Odpytywanie odbiornika 00EA | 00 | 8E | 0E | 01, dzielnik 1000 Hz |
| Tryb gry | 03 | 80 | 00 | Pamięć, dioda 08, stan |
| Efekt | 0F | 82 | 02 | Pamięć, dioda, efekt, parametry |
| Jasność | 0F | 84 | 04 | Pamięć, dioda, 0–255 |
| Tryb rolki, przyspieszenie, automatyka | 02 | 94, 96, 97 | 14, 16, 17 | Pamięć, stan |
| Przycisk | 02 | 8C | 0C | Pamięć, przycisk, warstwa 00, 7 bajtów |
| Lista i liczba profili | 05 | 81, 80 | — | Pojemność, zajęte numery |
| Aktywny profil | 05 | 84 | 04 | Numer 1–5 |
| Bateria | 07 | 80 | — | 0–255 |
| Uśpienie | 07 | 83 | 03 | Sekundy, 60–900 |
| Próg baterii | 07 | 81 | 01 | 0–255 |

Numery transakcji zależą od modelu i polecenia. Są w [tabeli modeli](../integrations/razer/src/settings/protocol/models.rs) i [tabeli podświetlenia](../integrations/razer/src/settings/protocol/lighting/models.rs).

Przed zapisem program odczytuje cały stan. Jeśli zmienił go przycisk profilu albo inny program, przerywa pracę. Wartość po każdym poleceniu porównuje z odczytem, o ile urządzenie go obsługuje. Przy niezgodności nie wysyła kolejnych poleceń i nie ponawia zapisu.

## Źródła

- OpenRazer: [myszy](https://github.com/openrazer/openrazer/blob/master/driver/razermouse_driver.c), [klawiatury](https://github.com/openrazer/openrazer/blob/master/driver/razerkbd_driver.c), [akcesoria](https://github.com/openrazer/openrazer/blob/master/driver/razeraccessory_driver.c), [formaty poleceń](https://github.com/openrazer/openrazer/blob/master/driver/razerchromacommon.c), [zakresy modeli](https://github.com/openrazer/openrazer/tree/master/daemon/openrazer_daemon/hardware). Korzystamy z samych faktów o protokole, bez kodu.
- OpenSnek: [Basilisk V4 HyperSpeed](https://github.com/gh123man/OpenSnek/blob/main/docs/research/BASILISK_V4_HYPERSPEED_USB.md) i [protokół USB](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md), w tym odczyt efektów, rolka, przyciski, profile i Naga V3 Pro.
- [Pomiary Basilisk V3 Pro w Windows](https://github.com/kev-landry/basilisk-configurator/blob/main/docs/protocol.md).
- [Test F13–F24 na Naga V3 Pro](https://github.com/A1mAssist/OpenSynapse/issues/55) i [tabela klawiszy USB HID](https://usb.org/sites/default/files/hut1_3_0.pdf#page=92).

## Weryfikacja

[Testy](../integrations/razer/src/settings/protocol/tests.rs) prowadzą rozmowę z wirtualnym urządzeniem. Dla każdego z 220 identyfikatorów zmieniają kolejno wszystkie ustawienia z panelu. Osobne przypadki sprawdzają dokładne bajty, przerwanie po fałszywym potwierdzeniu, równoczesną zmianę, ochronę makr i puste profile. Nie sprawdziliśmy tych ustawień na fizycznym sprzęcie.
