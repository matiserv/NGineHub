# Contributing to NGineHub

For a new device, identify the exact model and connection type. Document which features you tested on physical hardware and which still need verification. See the [device catalogue](checked.md) and the [integration SDK](sdk/README.md).

## Device artwork

Use your own schematic drawings for built-in integrations, community integrations and device packages. Show the controls and lighting zones needed for configuration. Keep manufacturer logos, official product photos, marketing renders and tracings of those assets out of the submission.

Use plain text for brand and model names in the manifest and documentation. Identify the source of any contributed artwork and confirm you can share it under the applicable [project license](docs/licenses.md). Follow the [SDK artwork requirements](sdk/README.md#custom-artwork) for dimensions, file sizes and SVG references.

## Checking changes

Run the [Windows checks](README.md#build-and-test) or the [Linux checks](docs/linux.md#build-and-run) for the code you changed. For artwork, include a preview at the size users will see and check both the device panel and the 2D layout. Remove serial numbers and personal information from screenshots and diagnostic reports.
