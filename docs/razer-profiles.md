# RazeNGine profiles, buttons and macros

Pick your Razer mouse or keyboard under **Devices** in the sidebar and open **Assignments → Profiles and buttons**. You can find this same editor in **Integrations → RazeNGine** and in the standalone `razengine.exe`. If you do not have hardware connected, you can prepare a profile in the integration tab and export it to a file.

## Your first assignment

1. In **Profiles and buttons**, select **New**. Name the profile, e.g., "Assembly". Select **Make default** if it should work outside a specific application.
2. Under **Input button**, choose **Mouse buttons → Mouse: back** (X1) or select a key on the keyboard. You can click a marked control on the drawing or pick it from the list. Use **Side keypad** for a mouse button that sends a keyboard code such as F13.
3. In **Action**, select **Key or shortcut**, e.g., Ctrl+Z. The orange color indicates the current selection, and the green bar indicates assignments on the displayed layer. **Default** removes the assignment.
4. Select the handling method from the table. With X1 in Add action mode, the browser may also navigate back a page.
5. Check **Enable bindings** and click **Apply**. Test the effect in the target application. The hub window ignores assignments so they can be modified.

| Mode | What happens on press | Two identical mice |
| --- | --- | --- |
| Add action | The original function remains. The hub also executes the selected action. | Separate assignments for each instance recognized by Windows. |
| Replace button (mouse) or Replace key (keyboard) | The hub intercepts the assigned input and executes the selected action. You can also select **Block**. | The mode covers all mice in Windows. You can enable only one set of assignments for this device class. |

The same rules apply to keyboards. If a two-mouse conflict occurs after reconnecting the hardware, select **Add action** for both or disable assignments for one of them. The keyboard can continue to function. You can assign the left mouse button, but at least one input must keep the left click. F12 is reserved for pausing assignments.

## Editor examples

The screenshots use simulated devices in the isolated editor. In this preview you can export a draft. Applying a profile and testing the input require a connected device.

![Basilisk V3 with the back button selected on the mouse drawing](images/razer-mouse-en.png)

[Naga X side keypad with F13 selected](images/razer-keypad-en.png) · [BlackWidow V3 TKL key layout](images/razer-keyboard-en.png) · [Macro editor with the five steps below](images/razer-macro-en.png)

## Import examples

Select **Profile details → Import** and open the file appropriate for the device. Both examples are for selecting text in the editor. The macro presses Home, waits 40 ms, and presses Shift+End. The second layer uses Ctrl+A.

| File | Select line | Select all |
| --- | --- | --- |
| [Mouse](../examples/profiles/mouse.json) | X2 or F13 from mouse panel | Hold X1 and press X2 |
| [Keyboard](../examples/profiles/keyboard.json) | F8 | Hold F9 and press F8 |

Before enabling, you can preview the steps in **Macros → Preview**. For testing, link the profile to a selected text editor and apply the changes. In **Add action** mode, the app also receives the original button.

## Mouse with a side keypad

If the mouse reports additional buttons as keys, select **Assignments → Side keypad**, specify the key sent by the mouse, and assign a macro to it. For example, on the [Naga panel](razer-settings.md#additional-mouse-buttons), you can save the **F13** key to the mouse memory and select F13 in the software profile. Numbered and F13–F24 buttons are visible on the grid. Other keys, including numeric ones, can be selected from the list.

Windows must assign the mouse keyboard interface to the same USB device. The hub adds an action for this instance and preserves the key signal, even in the regular mouse button replacement mode. A global assignment of the same key on the keyboard takes precedence. Select a different key on the mouse panel instead.

## Game profiles and a second layer

- In **Profile details**, select **Link a game or app** and specify the EXE file. The hub compares the name of the active process file. Applications with the same name in different directories trigger the same profile. When you switch to a different program, the assigned profile or the default profile returns.
- Selecting from the list opens the profile for editing. To change the active profile without opening the window, assign **Next profile** or **Previous profile**. Upon the next active window change, links to applications take precedence.
- To use **Second layer**, assign this function on the **Standard** layer to a holdable button. Switch the view to **Second layer** and assign the second action to other buttons. As long as you hold the layer button on this device, the new assignments are active. Other buttons retain their basic functions.

## Macros

Open **Macros** from the hub sidebar and choose the device and profile. From a device page you can also select **Create and assign macro** in **Assignments**. You can also start in **Macros → New macro** and select it later for several buttons.

- **Record keys and clicks** adds shortcuts, mouse clicks, wheel steps and time intervals. The hub suspends its navigation shortcuts in the recording field. Windows and other applications may reserve combinations. Enter those steps manually. Click inside the highlighted field. Recording ends when using **Stop**, Esc, exiting the field, or changing the window. The editor does not record activity in other applications.
- You can manually add a press, hold, release, or pause. You can move, duplicate, modify, or delete a step. Every hold must have a corresponding release. **Preview** shows the timeline without sending events to Windows.
- Options include single run, 1–100 repetitions, playback while holding, and enabling/disabling with a subsequent press. The scroll wheel sends discrete steps, so it does not support holding. To interrupt playback, you can also assign **Stop macros**.
- Changing the active window interrupts the current macro. The engine rejects its remaining steps and releases any held keys. During macro operation, hold **F12** to pause assignments. You can pause and resume them anytime in the system tray.

## Saving, transferring, and background operation

**Apply** saves the device configuration to `%LOCALAPPDATA%\NGineHub\bindings`. When assignments are enabled, closing the window leaves the app in the system tray. The **Quit** command stops the service. You can enable panel startup in Settings. After unplugging a device without a serial number, Windows may assign it a different identifier.

In **Profile details**, you will find duplication, deletion, import, and export. The NGineHub JSON format transfers one profile with macros between devices of the same type. Export omits the USB identifier, EXE file name, and enabled status. Import creates a copy without application association. Check the steps before applying. Synapse files require separate conversion. Each device can have 32 profiles. Each profile allows 256 assignments and 32 macros, with up to 128 steps per macro. A single pause can last from 1 ms to one minute.

## Scope of support

The editor is available for all mice and keyboards from the [RazeNGine catalog](review-razer.md#detection-scope). Programmable buttons require events that Windows provides as a key, mouse button, or scroll wheel. Buttons supported only in firmware, such as changing DPI on the mouse, may require separate setup in [mouse memory](razer-settings.md#additional-mouse-buttons). Hardware functions have separate read and write buttons. The profile software does not overwrite DPI, lighting, or onboard memory.

The editor and player are part of the [shared core](../core/runtime/src/bindings.rs). Per-device mode uses [Raw Input](https://learn.microsoft.com/en-us/windows/win32/inputdev/about-raw-input). In the [Windows hook](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc) replacement mode, an event can be stopped, but the physical keyboard is not identified. Windows [limits SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput) when trying to control a window with higher privileges. Games may also handle input directly, bypassing software events.

The reference point for operation was the Razer instructions for [macros](https://mysupport.razer.com/app/answers/detail/a_id/2003/kw/macro%20command) and [profiles](https://mysupport.razer.com/app/answers/detail/a_id/1909/). Verification includes [profile and macro tests](../core/runtime/src/bindings/tests.rs), [window and device switching](../core/runtime/src/bindings/service/tests.rs), and an isolated editor view. Full confirmation of additional button functionality and HID saving requires testing on a specific model and firmware version.
