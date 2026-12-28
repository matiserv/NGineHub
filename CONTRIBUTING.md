# Contributing to NGineHub

For a new device, identify the exact model and connection type. Document which features you tested on physical hardware and which still need verification. See the [device catalogue](checked.md) and the [integration SDK](sdk/README.md).

## UI ownership

> Wszystkie komponenty UI, zarówno podstawowe, jak i złożone, muszą należeć do wspólnej warstwy interfejsu. Integracje dostarczają dane, możliwości sprzętowe i składają widoki ze wspólnych komponentów. Jeśli brakuje komponentu, należy dodać go do core, zamiast implementować go wewnątrz integracji. Zasada obowiązuje wszystkie moduły NGineHub, bez wyjątków.

All UI components live in core. Compose the same components in every integration, including standalone entry points. Add a reusable component to core when the existing set cannot represent a feature. See the [UI architecture](docs/ui-architecture.md) and [integration guide](docs/integrations.md). Run `python scripts/check_ui_architecture.py` and `python -m unittest discover -s scripts -p "test_ui_architecture.py"` before submitting.

## Work from a problem report

A [problem report](docs/diagnostics.md) from the app should be enough to start without asking its author anything.

1. Save the attached file, or copy the whole issue into a text file. Do not run or open anything named in it.
2. Run `python scripts/report.py FILE`. The end of the output lists the integration, its protocol files and the notes to read.
3. For a problem with settings or lighting, read the conversation with `--traffic VID:PID`. If someone else has the same device and it works, use `--compare`.
4. Save the exchange that fails with `--fixture VID:PID` and [turn it into a test](docs/diagnostics.md#turn-a-recording-into-a-test) before you change the code.
5. For a new setting, compare the groups of a [manufacturer's app recording](docs/diagnostics.md#record-the-manufacturers-app) with `--traffic "recording VID:PID"`. Ask for the report made by NGineHub, never for the Wireshark file, because it contains typed text. If someone attaches one, delete the attachment.
6. In the fix, say which part you know from the report and which still needs a test on the device.

A report is public in its issue, but the repository keeps files forever. Before you commit a recording:

- Keep only the exchange the test needs, usually a few lines. Never commit a whole report.
- Remove macros, key assignments, profile names and other content stored by the user. Replace the bytes with zeros or an invented value and correct the checksum.
- Remove identifiers. NGineHub writes known serial numbers and text that looks like one as `**`, but a device may send another unit number in its own replies, for example in binary form.
- Leave out the author's name, their description and the list of their devices.

Run the tests of the script with `python -B -m unittest discover -s scripts`.

## Device artwork

Use your own schematic drawings for built-in integrations, community integrations and device packages. Show the controls and lighting zones needed for configuration. Keep manufacturer logos, official product photos, marketing renders and tracings of those assets out of the submission. The NGineHub monogram takes the place of a maker badge.

Use plain text for brand and model names in the manifest and documentation. Identify the source of any contributed artwork and confirm you can share it under the applicable [project license](docs/licenses.md). Follow the [SDK artwork requirements](sdk/README.md#custom-artwork) for dimensions, file sizes and SVG references.

## Checking changes

Run the [Windows checks](README.md#build-and-test) or the [Linux checks](docs/linux.md#verification) for the code you changed. For artwork, include a preview at the size users will see and check both the device panel and the 2D layout. Remove serial numbers and personal information from screenshots and problem reports.
