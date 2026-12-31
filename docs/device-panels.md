# Find and configure a device

## Open the right panel

1. Connect the device or its receiver and wake it. Close other software controlling the same hardware.
2. On **Dashboard**, find the model in **My devices**. Press **F5** to refresh. Choose **Requirements** on the card if the device needs a driver, a connection or a running service.
3. Open the device and check the connection before editing. When a mouse or keyboard is on its cable, its receiver usually has no card of its own. If the hub cannot tell what uses a receiver, you see two entries. If you have two identical devices and cannot tell them apart, unplug one and refresh.
4. To keep the panel within reach, choose **Edit dashboard** and pin the connected device. Drag a widget by its header to move it or use the right handle to resize it. Choose **Save**.

![Dashboard with connected hardware, battery levels and shortcuts](images/dashboard-en.png)

## Read the drawing

Click the thumbnail for a larger view. The device panel uses the controls and lighting zones available on that connection. Select a marked button to edit an assignment, or use the list if there is no corresponding marker. Under **Lighting**, a single target may control an entire section of a keyboard or a strip. See [painting and LED lengths](rgb.md#colour-order-and-painting).

The [illustration index](device-artwork.csv) distinguishes a drawing selected by the integration (`model`) from an enclosure shared by similar products (`family`). Check both the model name and device type. Editions can share a picture, and a family drawing can differ from your revision. Where present, the NGineHub badge takes the place of the maker's mark.

| What you see | How to interpret it |
| --- | --- |
| A familiar enclosure with no editable controls | Check the [Windows catalogue](../checked.md) or [Linux integration list](linux.md#devices-and-lighting). Detection alone identifies the model. |
| Several markers on one wheel | Scroll up, scroll down, press and tilt can be separate actions. The marker count can exceed the number of physical switches. |
| A different key shape or an absent key | Check the selected [keyboard layout and matrix](keyboard-controls.md). The app adds keys separately from the enclosure. |
| A sample of color in RGB Studio | A detailed light map may be unavailable. Check the actual zones in the device panel before painting. |

## Save and check a change

For **device settings**, adjust one value at a time and check the button offered by the panel. **Save to device** requests an onboard write. **Apply** can change only the current session. A change to a live profile may disappear when you disconnect the device. [RGB Studio](rgb.md#rgb-studio) saves its own profiles automatically.

On Windows, the [Corsair NIGHTSWORD RGB and wired IRONCLAW RGB](review-corsair.md) use a live DPI profile. Keep the mouse connected until the readback finishes. Polling rate is read-only. The IRONCLAW RGB Wireless uses a different protocol even over its cable.

If a write is interrupted, the device may have accepted only some values. Reconnect the same unit, choose **Read again** and check the results. When available, use **Restore previous settings** or select a snapshot under **Earlier settings**. Check the values and any skipped fields before saving. Only settings the app could read can be recovered this way.

## Report a mismatch

Include the exact model, connection, hardware revision if known, and the affected button, key or zone. For a wrong drawing, a cropped picture with the discrepancy marked is usually enough. Hide serial numbers and personal details. A [diagnostic report](diagnostics.md) helps with detection and communication issues. Review it before sharing. A USB recording is optional and must be removed separately from the device conversation.
