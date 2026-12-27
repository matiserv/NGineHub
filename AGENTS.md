# NGineHub

## Wspólny interfejs

> Wszystkie komponenty UI, zarówno podstawowe, jak i złożone, muszą należeć do wspólnej warstwy interfejsu. Integracje dostarczają dane, możliwości sprzętowe i składają widoki ze wspólnych komponentów. Jeśli brakuje komponentu, należy dodać go do core, zamiast implementować go wewnątrz integracji. Zasada obowiązuje wszystkie moduły NGineHub, bez wyjątków.

- Dotyczy huba, aplikacji samodzielnych, integracji, dołączanych pakietów SDK i narzędzi. Wybierz istniejący model z `core/runtime` i komponent z `core/ui`. Obsługę powłoki systemowej współdziel w `core/platform` lub `core/tray`.
- W integracji deklaruj możliwości sprzętu, stabilną tożsamość, geometrię i obsługę protokołu. Składaj widok z publicznego API komponentów. Nie dodawaj tam zależności GPUI, własnych drzew widoków, akcji rysujących ani lokalnych odpowiedników edytorów.
- Przed dodaniem nowej funkcji przeczytaj [umowę dla integracji](docs/integrations.md) i [opis architektury UI](docs/ui-architecture.md).
- Uruchom `python scripts/check_ui_architecture.py` oraz `python -m unittest discover -s scripts -p "test_ui_architecture.py"`. Dla zmian UI sprawdź zachowanie na małym i dużym oknie i tłumaczenia PL, EN, DE, FR.
