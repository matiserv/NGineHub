# Aktualizacje NGineHub na Windows x64

Hub pobiera [opis najnowszego wydania](https://docs.github.com/en/rest/releases/releases#get-the-latest-release) z publicznego API repozytorium [matiserv/NGineHub](https://github.com/matiserv/NGineHub/releases). Sprawdzenie nie wymaga tokena. HTTP 404 oznacza brak dostępnego wydania. Taką samą odpowiedź może zwrócić prywatne repozytorium. Limit zapytań GitHuba, problemy z siecią i błędne metadane powodują zgłoszenie błędu.

## Warunki instalacji

- Hub porównuje tag `vMAJOR.MINOR.PATCH` z wersją uruchomionego programu według SemVer. Pomija równe i starsze wersje, odrzuca szkice, wydania testowe i tagi z dopiskiem po numerze wersji.
- Wydanie musi zawierać dokładnie jeden plik `NGineHub-Setup-x64.exe`. Hub sprawdza jego [metadane GitHuba](https://docs.github.com/en/rest/releases/assets#get-a-release-asset), w tym stan `uploaded`, rozmiar od 1 bajtu do 512 MiB i pole `digest` z sumą SHA-256. Adres musi odpowiadać wzorcowi `https://github.com/matiserv/NGineHub/releases/download/vMAJOR.MINOR.PATCH/NGineHub-Setup-x64.exe`.
- Po potwierdzeniu przez użytkownika hub pobiera instalator do losowego podkatalogu `%LOCALAPPDATA%\Temp\NGineHub`. Sprawdza długość i SHA-256 pliku na dysku. Od początku kontroli do uruchomienia kreatora [blokuje zapis i usunięcie pliku](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew).
- Udany start kreatora nie gwarantuje zakończenia instalacji. Kreator instaluje aplikację dla bieżącego użytkownika. Osoby używające wersji przenośnej mogą pobrać osobne archiwum `NGineHub-portable-x64.zip` ze strony wydań.
- Po błędzie hub próbuje usunąć pobrany plik od razu. Windows blokuje używany instalator, dlatego przy kolejnym sprawdzeniu hub sprząta pozostałe instalatory starsze niż 10 minut. Inne pliki pozostają na dysku.

## Transport i ograniczenia

Hub uruchamia systemowy `curl.exe` przez [GetSystemDirectoryW](https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getsystemdirectoryw). Pomija `PATH` oraz konfigurację `.curlrc`. Wymaga [obsługi HTTPS i przekazywania kodu HTTP przez `%{stderr}`](https://curl.se/docs/manpage.html#-w). Brak zgodnego narzędzia przerywa sprawdzenie. API ma limit 2 MiB i 20 s bez przekierowań. Pobieranie instalatora trwa najwyżej 300 s i dopuszcza do trzech przekierowań HTTPS do dystrybucji pliku przez GitHub. Limit zestawienia połączenia wynosi 10 s.

**Granica zaufania** obejmuje GitHub i konta z prawem publikowania wydań. Suma pobrana z tego samego wydania pozwala wykryć uszkodzenie pliku lub podmianę po sprawdzeniu. Nie potwierdza niezależnie tożsamości wydawcy. Pliki wydania nie mają podpisu Authenticode, więc SmartScreen może ostrzegać o nieznanym wydawcy. W repozytorium warto włączyć [ochronę przed modyfikacją opublikowanych wydań](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases).

## Podpis pochodzenia

Od wersji 0.2.0 GitHub Actions podpisuje pliki wydania przez [Artifact Attestations](https://docs.github.com/en/actions/security-for-github-actions/using-artifact-attestations/using-artifact-attestations-to-establish-provenance-for-builds). Podpis potwierdza, z którego commita i workflow tego repozytorium powstał plik. Sprawdzisz go w [GitHub CLI](https://cli.github.com/):

```powershell
gh attestation verify NGineHub-Setup-x64.exe --repo matiserv/NGineHub
```

Windows ani hub nie sprawdzają tego podpisu same.

## Weryfikacja

Testy `cargo test -p nginehub update::tests --locked` działają offline i nie uruchamiają instalatora. Po pierwszej publikacji trzeba jeszcze sprawdzić pełny przebieg na maszynie testowej z Windows x64, od wykrycia nowszego tagu po uruchomienie zaktualizowanego huba. Za budowanie paczek i publikację z nowego tagu odpowiada [konfiguracja GitHub Actions](../.github/workflows/windows.yml).
