# LifeNgine

Zamiennik Logitech G HUB dla kierownicy G29 i innych urządzeń Logitech G, napisany w Rust i GPUI.
Ma dwie części: **silnik**, który działa w tle z ikoną obok zegara, i **okno**, które można zamknąć.

## Instalacja

Uruchom `NGineHub-Setup-x64.exe`. Instaluje się dla bieżącego użytkownika, bez praw administratora.
Potem w zakładce Program wyłącz autostart G HUB.

**Nie odinstalowuj G HUB.** Jego sterownik i biblioteka dają grom siłę zwrotną, także gdy sam G HUB
nie działa.

## Co jest sprawdzone

| Sprawdzone na G29 | Czeka na sprawdzenie |
| --- | --- |
| zakres, sprężyna, tłumienie, próby siły, podgląd położenia | pedały i przyciski na żywo |
| czułość osi kierownicy | czułość pedałów |
| siła przez DirectInput bez G HUB | siła i diody w prawdziwej grze |
| wyjście z trybu PS4 (narzędziem testowym) | to samo przez silnik, po przepięciu kabla |
| profil gry, diody i ukrywanie przycisku z udawaną grą | dodatek w prawdziwym ETS2 |
| | wszystkie inne urządzenia: kierownice, myszy, klawiatury, słuchawki |

Czego jeszcze nie ma: zakresu osobno dla każdego auta, trybu gry i klawisza MR w klawiaturach oraz
edycji profili zapisanych w klawiaturze.

## Budowa

| Folder | Zawartość |
| --- | --- |
| `core` | protokół, ustawienia, rozmowa okna z silnikiem; bez dostępu do sprzętu |
| `device` | dostęp do urządzeń w Windows |
| `engine` | silnik |
| `panel` | okno |
| `ets2` | dodatek do Euro Truck Simulator 2 i American Truck Simulator |
| `probe` | narzędzie testowe w konsoli |

Testy: `cargo test --workspace`. Ustawienia leżą obok programu w `lifengine.json`, a kopie pamięci
myszy w folderze `kopie`. Kopie zostają na dysku także po odinstalowaniu.
Plan i wyniki badań: [PLAN.md](PLAN.md), [URZADZENIA.md](URZADZENIA.md).
