# Profile, przyciski i makra RazeNGine

Wybierz **Rozpoznane urządzenia → Mysz** lub **Klawiatura**, a następnie konkretny egzemplarz Razer. Ten sam edytor znajdziesz w **Integracje → RazeNGine** i w samodzielnym `razer.exe`. Jeśli nie masz podłączonego sprzętu, możesz przygotować profil w karcie integracji i wyeksportować go do pliku.

## Pierwsze przypisanie

1. W **Profilach i przyciskach** wybierz **Nowy**. Nadaj profilowi nazwę, np. „Montaż”. Wybierz **Ustaw jako domyślny**, jeśli ma działać poza konkretną aplikacją.
2. Przejdź do **Przypisań**. Kliknij boczny przycisk X1 na rysunku myszy lub klawisz na klawiaturze. Pozostałe klawisze, w tym blok numeryczny i multimedia, znajdziesz na liście.
3. W **Działaniu** wybierz **Klawisz lub skrót**, np. Ctrl+Z. Pomarańczowy kolor oznacza bieżący wybór, zielony pasek wskazuje przypisania na wyświetlanej warstwie. **Domyślne** usuwa przypisanie.
4. Wybierz sposób obsługi z tabeli. Dla X1 w trybie dodawania akcji przeglądarka może również cofnąć stronę.
5. Zaznacz **Włącz przypisania** i kliknij **Zastosuj**. Sprawdź efekt w docelowej aplikacji. We własnym oknie hub pomija przypisania, żeby można było je zmienić.

| Tryb | Co dzieje się po naciśnięciu | Dwie identyczne myszy |
| --- | --- | --- |
| Dodaj akcję | Oryginalna funkcja pozostaje, hub wykonuje też wybraną akcję. | Osobne przypisania dla każdego egzemplarza rozróżnianego przez Windows. |
| Zastąp przycisk | Hub przechwytuje przypisane wejście i wykonuje wybraną akcję. Można też wybrać **Zablokuj**. | Tryb obejmuje wszystkie myszy w Windows. Można włączyć tylko jeden zestaw przypisań dla tej klasy urządzeń. |

Te same zasady dotyczą klawiatur. Jeśli po ponownym podłączeniu sprzętu wystąpi konflikt dwóch myszy, wybierz **Dodaj akcję** dla obu albo wyłącz przypisania jednej z nich. Klawiatura może działać dalej. Lewy przycisk myszy jest chroniony, a F12 jest zarezerwowany do wstrzymywania przypisań.

[Widok myszy](images/razer-mouse-pl.png) · [Panel boczny](images/razer-keypad-pl.png) · [Widok klawiatury](images/razer-keyboard-pl.png) · [Edycja makra](images/razer-macro-pl.png)

## Przykłady do zaimportowania

Wybierz **Szczegóły profilu → Importuj** i otwórz plik odpowiedni dla urządzenia. Oba przykłady służą do zaznaczania tekstu w edytorze. Makro naciska Home, czeka 40 ms i naciska Shift+End. Druga warstwa używa Ctrl+A.

| Plik | Zaznacz wiersz | Zaznacz wszystko |
| --- | --- | --- |
| [Mysz](../examples/profiles/mouse.json) | X2 lub F13 z panelu myszy | Przytrzymaj X1 i naciśnij X2 |
| [Klawiatura](../examples/profiles/keyboard.json) | F8 | Przytrzymaj F9 i naciśnij F8 |

Przed włączeniem możesz obejrzeć kroki w **Makra → Podgląd**. Do próby powiąż profil z wybranym edytorem tekstu i zastosuj zmiany. W trybie **Dodaj akcję** program otrzymuje także pierwotny przycisk.

## Mysz z panelem bocznym

Jeśli mysz zgłasza dodatkowe przyciski jako klawisze, wybierz **Przypisania → Panel boczny**, wskaż klawisz wysyłany przez mysz i przypisz do niego makro. Na przykład na [obsługiwanym panelu Naga](razer-settings.md#dodatkowe-przyciski-myszy) można ustawić **Klawisz lub skrót → F13** w pamięci myszy i wybrać F13 w profilu programowym. Przyciski z cyframi i F13–F24 są widoczne na siatce. Inne klawisze, w tym numeryczne, można wybrać z listy.

Windows musi przypisać interfejs klawiatury myszy do tego samego urządzenia USB. Hub dodaje działanie dla tego egzemplarza i zachowuje sygnał klawisza, również w trybie zastępowania zwykłych przycisków myszy. Globalne przypisanie tego samego klawisza na klawiaturze ma pierwszeństwo. Wybierz wtedy inny klawisz na panelu myszy.

## Profile gier i druga warstwa

- W **Szczegółach profilu** wybierz **Powiąż z grą lub aplikacją** i wskaż plik EXE. Hub porównuje nazwę pliku aktywnego procesu. Aplikacje o tej samej nazwie w różnych katalogach wywołują ten sam profil. Kiedy przechodzisz do innego programu, wraca przypisany mu profil lub profil domyślny.
- Wybór na liście otwiera profil do edycji. Aby zmieniać aktywny profil bez otwierania okna, przypisz **Następny profil** lub **Poprzedni profil**. Przy kolejnej zmianie aktywnego okna powiązania z aplikacjami mają pierwszeństwo.
- Aby użyć **Hypershift**, przypisz tę funkcję na warstwie **Podstawowe** do przycisku, który można przytrzymać. Przełącz widok na **Hypershift** i nadaj innym przyciskom drugie działanie. Dopóki trzymasz przycisk warstwy na tym urządzeniu, działają nowe przypisania. Pozostałe przyciski zachowują funkcje podstawowe.

## Makra

W **Przypisaniach** wybierz **Utwórz i przypisz makro**. Możesz też zacząć w **Makra → Nowe makro** i wybrać je później dla kilku przycisków.

- **Nagrywaj klawisze i kliknięcia** dopisuje skróty, kliknięcia i odstępy czasu. Klikaj wewnątrz podświetlonego pola. Nagrywanie kończy się po użyciu **Zatrzymaj**, Esc, wyjściu z pola lub zmianie okna. Edytor nie nagrywa pracy w innych aplikacjach.
- Ręcznie dodasz naciśnięcie, przytrzymanie, zwolnienie lub przerwę. Możesz przesunąć, powielić, zmienić albo usunąć krok. Każde przytrzymanie musi mieć odpowiadające zwolnienie. **Podgląd** pokazuje oś czasu bez wysyłania zdarzeń do Windows.
- Do wyboru są jeden przebieg, 1–100 powtórzeń, odtwarzanie podczas trzymania oraz włączanie i wyłączanie kolejnym naciśnięciem. Rolka działa impulsowo, więc nie obsługuje trzymania. Do przerwania odtwarzania możesz też przypisać **Zatrzymaj makra**.
- Zmiana aktywnego okna przerywa bieżące makro. Silnik odrzuca jego pozostałe kroki i zwalnia przytrzymane przez siebie klawisze. W czasie działania makra przytrzymaj **F12**, aby wstrzymać przypisania. W zasobniku możesz je wstrzymać i wznowić w dowolnej chwili.

## Zapis, przenoszenie i praca w tle

**Zastosuj** zapisuje konfigurację egzemplarza w `%LOCALAPPDATA%\NGineHub\bindings`. Po włączeniu przypisań zamknięcie okna pozostawia aplikację w zasobniku. Polecenie **Zakończ** zatrzymuje obsługę. Autostart panelu można włączyć w ustawieniach. Po przepięciu urządzenia bez numeru seryjnego Windows może nadać mu inny identyfikator.

W **Szczegółach profilu** znajdziesz duplikowanie, usuwanie, import i eksport. Format JSON NGineHub przenosi jeden profil z makrami między urządzeniami tego samego typu. Eksport pomija identyfikator USB, nazwę pliku EXE i stan włączenia. Import tworzy kopię bez powiązania z aplikacją. Sprawdź kroki przed zastosowaniem. Pliki Synapse wymagają osobnej konwersji. Na urządzenie przypadają 32 profile, na profil 256 przypisań i 32 makra, na makro 128 kroków. Pojedyncza przerwa może trwać od 1 ms do minuty.

## Zakres obsługi

Edytor jest dostępny dla wszystkich myszy i klawiatur z [katalogu RazeNGine](review-razer.md#zakres-rozpoznawania). Przyciski programowe wymagają zdarzeń, które Windows udostępnia jako klawisz, przycisk myszy lub rolkę. Przyciski obsługiwane wyłącznie w firmware, takie jak zmiana DPI w części myszy, mogą wymagać osobnego ustawienia w [pamięci myszy](razer-settings.md#dodatkowe-przyciski-myszy). Funkcje sprzętowe mają osobne przyciski odczytu i zapisu. Profil programowy nie nadpisuje DPI, oświetlenia ani pamięci urządzenia.

Edytor i odtwarzacz są częścią [wspólnego rdzenia](../core/runtime/src/bindings.rs). Tryb pojedynczego egzemplarza korzysta z [Raw Input](https://learn.microsoft.com/en-us/windows/win32/inputdev/about-raw-input). W trybie zastępowania [procedura systemowa](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc) może zatrzymać zdarzenie, ale nie identyfikuje fizycznej klawiatury. Windows [ogranicza SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput) przy próbie sterowania oknem z wyższymi uprawnieniami. Gry mogą też obsługiwać wejście bezpośrednio i pomijać zdarzenia programowe.

Punktem odniesienia dla sposobu pracy były instrukcje Razer dotyczące [makr](https://mysupport.razer.com/app/answers/detail/a_id/2003/kw/macro%20command) i [profili](https://mysupport.razer.com/app/answers/detail/a_id/1909/). Weryfikacja obejmuje [testy profili i makr](../core/runtime/src/bindings/tests.rs), [przełączanie okien i urządzeń](../core/runtime/src/bindings/service/tests.rs) oraz izolowany widok edytora. Pełne potwierdzenie działania dodatkowych przycisków i zapisu HID wymaga prób na konkretnym modelu i wersji firmware.
