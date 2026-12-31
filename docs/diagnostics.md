# Diagnostic reports

A report should be enough to fix a problem even if its author never writes again. NGineHub therefore collects what a maintainer would otherwise ask for: the exact devices, the software around them, the errors and the recorded conversation with the device.

## Create a report

1. Repeat the problem while NGineHub is running.
2. Open **Settings → About → Problem report**.
3. Choose what went wrong and which device it concerns. Unrecognised devices are on the list too.
4. Describe what you did, what happened and what you expected.
5. If you can, [record the manufacturer's app](#record-the-manufacturers-app). For a device NGineHub does not support, it is the most useful part.
6. Check the preview. Select **Copy summary** and paste the text into the [report form](https://github.com/matiserv/NGineHub/issues/new?template=app_report.yml).
7. Select **Save report** if you want to share the file as well. A device conversation and a USB recording are separate attachments within that file. Turning off the conversation leaves the recording in place. Remove the recording separately or share only the reviewed summary.

If the window does not open, run `nginehub.exe --report`. It saves a diagnostic report without your answers or a USB recording and shows it in its folder. Review the file before sharing it.

NGineHub never sends a report. It stays on your computer until you attach it yourself.

## Record the manufacturer's app

A recording shows which commands the original app sends when you change a setting. You can record from the problem report itself or add a file recorded with Wireshark. Both ways use the same rules: NGineHub keeps only the exchange with the selected device and removes private data before anything reaches the report.

### Record from the problem report

Live recording is experimental. NGineHub only listens. It installs no driver, resets no USB port and sends nothing to the device.

1. Windows needs the free [USBPcap](https://desowin.org/usbpcap/) driver, which you install yourself. Restart the computer afterwards. Linux needs a [small helper](linux.md#usb-recording).
2. Close the manufacturer's app completely, also from the notification area, and close other lighting programs. The app asks some devices, for example from Logitech, what their commands mean only once, when it starts. If that is missing from the recording, NGineHub cannot tell a DPI change from a macro and leaves the commands out.
3. Select the device in the problem report and then **Record now**. It can also be a device that NGineHub does not recognise.
4. Read the notes that appear before every recording and select **Start recording**. Confirm the system's question.
5. Start the manufacturer's app and wait until it shows the device.
6. Change one setting at a time in the manufacturer's app. Before each change, write in NGineHub what you are about to change and select **Mark step**.
7. Select **Finish recording**.

If you record a keyboard, do not type on it while you change settings, and wait three seconds after writing a step on it. Unknown commands and light changes sent within two seconds after a key press are left out, because lights that react to keys would show what you typed.

The recording ends on its own after 10 minutes, at the size limit or when the device is unplugged. It stays in memory until you [save it to a file](#save-the-raw-recording). Leaving the page cancels a live session. Wait for the capture component to finish before starting again. The report distinguishes losses in the application from losses reported by the operating system. An unavailable count does not mean zero.

The program reserves the selected device across its processes, including devices sharing a receiver. This reservation covers the current Windows session or Linux processes with the same effective user ID and a shared `/tmp` directory. It will refuse to start if another recorder owns it or a program cannot confirm that it has finished its device operations. Windows checks that the capture process belongs to its job before accepting data. On Linux, permission is checked for the bus of the selected device. Once NGineHub has finished closing the recorder, it releases the reservation.

**NGineHub lets go of the device first.** The window, the lighting engines and the OpenRGB server started by NGineHub stop all commands to it and confirm that nothing is still in progress. A program of NGineHub started later respects this too. Without the confirmation the recording does not start. After the recording, a cancellation or a crash the device is used again. NGineHub cannot promise this for other programs, so close them yourself.

**Windows does not say which part of a device sent a packet.** NGineHub works it out only from the descriptions of the reports: a packet belongs to an interface when no other one could have sent it. If two interfaces have reports with the same numbers and lengths, or one has no description, the packets that could come from either stay hidden and are only counted as `no-description`. Replies, and sometimes commands, are then missing from the report.

### Save the raw recording

After a recording ends, **Save the .pcap recording** writes everything the selected device exchanged to a file that Wireshark can open. The button also appears when NGineHub found nothing useful in the recording. Choose a folder in the system window. The app then shows the file there and prints its path.

> [!WARNING]
> The `.pcap` file is not part of the report and nothing is removed from it. It holds pressed keys and the serial number. Do not publish it or attach it to an issue.

The copy lives in memory only as long as this step of the report, for at most 30 minutes, and takes up to 64 MB. If the recording was longer, the page says that the file does not include its end. A recording that was not saved cannot be recovered.

### Unrecognised packets

Every packet belongs to one of three groups.

| Group | What happens |
|---|---|
| Safe | in the report |
| Unrecognised | configuration commands NGineHub does not know. Left out unless you add them. They stay in memory for up to 30 minutes, and the oldest go first when space runs out |
| Protected | key presses, mouse movement and buttons, other devices, serial numbers, names, macros and anything that could be one of them. Removed at once. No option brings them back |

To help with a new device, switch on **Include unrecognised configuration packets**, look through the packets, switch off those you do not want to share and select **Add selected to this report**. Unrecognised data may contain private information. Review the final preview, including the counts of selected, included and omitted entries. The size limit or the final privacy check may remove some of your selections. A report can describe up to 50 steps.

Consent applies to this report and this device. Leaving the wizard or withdrawing consent discards the optional selection. Changing the device removes the attachment. If the device disappears, return to the selection or remove the attachment before saving. Saving a report consumes the consent. An earlier save cannot overwrite a file with the same name.

### Record with Wireshark

> [!WARNING]
> The recorded file contains everything that went through the same USB controller, including text typed on a USB keyboard. Never attach the `.pcapng` or `.pcap` file to an issue. Attach only the report saved by NGineHub, and delete the recording when you no longer need it.

While recording, do not type anything and do not edit or play macros. Unknown commands sent within two seconds after a key press on the recorded device are left out. NGineHub removes the macros of protocols it knows, but it cannot recognise a macro sent to a new device. Such a command is one of the unrecognised packets, so it would be readable in the report if you added it.

#### Windows

1. Install [Wireshark](https://www.wireshark.org/download.html) and select **USBPcap** in its installer. Restart the computer if the installer asks for it.
2. Close NGineHub, also from the notification area. Two apps that talk to one device would mix in the recording.
3. Open the manufacturer's app, set the values you will start from and close it completely, also from the notification area.
4. Start Wireshark and double-click the **USBPcap** interface that your device is on. If there are several, the gear icon next to each lists its devices.
5. Unplug the device and connect it again while recording. The file then has its full description. Without it some replies are left out.
6. Start the manufacturer's app and wait until it shows the device. Only then does the file say [what its commands mean](#record-from-the-problem-report).
7. Change one setting and save it. Wait at least 3 seconds and change the next one. Write the changes down in the same order, for example "DPI 800 to 1600".
8. Stop the recording and save it as `.pcapng`.
9. Start NGineHub, open the problem report, select the same device and then **Choose file** under **Add a recording of the manufacturer's app**. Enter your changes in order, separated by semicolons.

A few changes are enough. Change the same setting to two or three values, because the difference between them shows where the value is stored.

#### Linux

The manufacturer's app has to run on the same computer, for example in a virtual machine that the USB device is passed to, or as a web configurator in a browser.

1. Load the module with `sudo modprobe usbmon`.
2. Find the bus of the device with `lsusb`. `Bus 003` means the interface `usbmon3`.
3. Record that interface in Wireshark, or with `sudo tcpdump -i usbmon3 -s 0 -w recording.pcap`.
4. Follow steps 5 to 9 above. Open the web configurator only after the recording has started.

### What is left out

The `classes` line of the report counts the packets of the three [groups](#unrecognised-packets). The `left out` line counts the reasons. Protected packets are counted only roughly (`<10`, `<100`, `<1000`, `1000+`), because an exact number would tell how much was typed.

| Reason | Meaning | What stays |
|---|---|---|
| `input-report` | key presses, mouse movement, media keys and every other report that may hold them | the number of such reports |
| `no-matching-request` | a report from the manufacturer's collections that does not answer a command | as above |
| `no-description` | neither the recording nor the connected device says what the report means | as above |
| `lock-lights` | Caps Lock and the other locks | as above |
| `after-key-press` | an unknown command or a light change sent within two seconds after a key press on the same device, and the reply to it. While a key is held or an effect fades, the time is longer | the number, without length |
| `function-not-seen` | a Logitech command whose meaning the app asked for [before the recording](#record-from-the-problem-report) | the number of such reports |
| `stream` | the same unknown command 15 or more times per second for over 3 seconds, usually an animation | as above |
| `other-device`, `sound`, `other-transfer` | another device, sound and transfers that are not HID reports | as above |
| `serial-number`, `name`, `key-assignment`, `macro`, `onboard-memory`, `screen-image` | private data in a command NGineHub knows | time, length and the bytes before it. A serial number in the middle of a report has `**` for each byte |
| `unknown-bytes` | bytes our code does not understand, in a command it knows | the rest of the report. In the middle there is `**` for each hidden byte |
| `looks-like-serial` | at least 8 letters, digits, `-` or `_` in a row, with 4 or more digits, also as UTF-16 | the rest of the report, with `**` for each hidden byte |
| `live-lights` | colours of a light frame | time to the second, length and the command |
| `not-recorded` | the recording has only the beginning of the report | time to the second, report number and length |
| `unrecognised` | an unknown command. The only reason you can overrule | everything if you added it, otherwise time to the second, report number and length |

Only an unambiguous reply to a matching request may supply data. A common prefix alone cannot authorise private bytes. Missing, delayed or conflicting feature descriptions can suppress an entire HID++ reply. Authentication traffic and ambiguous HID data stay protected even if unrecognised configuration packets are selected.

The importer tracks the recording source, USB configuration and alternate interface. It keeps two connections separate unless the source, device version and known serial number agree. A missing completion remains unconfirmed. Report directions require independent evidence. After kernel packet loss the Linux helper stops trusting its interface map for the rest of the session.

Some apps receive key presses through the same collection as the answers, so NGineHub hides the contents whenever it is not sure. A real answer can also lose its contents this way. Some things cannot be recognised:

- the first event that happens to look like an answer of an unknown device,
- a serial number that is encrypted, split between two reports or unknown to the system and not written as text,
- lights of the recorded device that react to another keyboard, because the keys of that keyboard are not in the recording. This is why the time of a light change is rounded to a second,
- keys that a device reports only to the manufacturer's app, when the app keeps asking for them and no ordinary key press is in the recording.

Read the preview before you publish the report.

NGineHub reads files up to 1 GB. It stops at 64 connections of the device, 16 serial numbers or a very large number of commands and marks the report as incomplete. If the recording has several identical devices, each gets its own sections.

## What it contains

| Section | Content |
|---|---|
| Header | version, build, system, language, time since start |
| `problem` | your answers |
| `findings` | likely causes the app noticed on its own |
| `computer` | motherboard, graphics cards |
| `devices` | every HID device with its USB numbers, interfaces, report lengths and the integration that recognised it. A second USB device of a recognised one, such as the lights of a microphone, is marked `part of` it. The selected device and unrecognised ones also have their HID report descriptors |
| `programs` | running vendor apps that may use the same devices |
| `state` | shared RGB, OpenRGB, engines and extensions |
| `pace` | how each program keeps up with the lights of each device |
| `events` | recent actions and full error messages |
| `traffic` | statistics for each device and the latest reports exchanged with it |
| `recording-info`, `recording` | what the manufacturer's app exchanged with the selected device, only if you added a recording and only in the saved file |
| `crash` | the cause of a crash from the last 14 days |

**Include the conversation with the device** controls the recent journal for the selected device. It leaves the separate USB recording untouched. The copied summary omits the packet contents of both. If you have concerns about macros, device memory or assignments, share just the summary after reviewing it.

Each process limits its journal response to 4 MiB of encoded JSON. If the recent traffic does not fit, the sender keeps newer entries and records how many older rows it omitted. A timeout ends that request. The rest of the report can still be prepared.

In `[pace]`, `queued` counts accepted frames and `frames` counts successful driver calls. `repeats` are included in `frames`. A UDP send cannot confirm physical delivery. `replaced` counts superseded frames. Measurements marked `inactive` belong to recently closed outputs. Up to 64 inactive entries remain for up to five minutes. Rates use measured intervals within bursts, excluding pauses of a second or longer.

## Privacy

- Account name, computer name, user folders and USB serial numbers are masked.
- Keys, buttons and movement are never recorded. A report that may hold them only raises a counter. This also covers a keyboard or media keys that share one interface with the manufacturer's collection, as is usual on Linux.
- The same rules apply to the journal, a recording from a file, a live recording and the description of a crash. They are described in [How private data is recognised](#how-private-data-is-recognised).
- A serial number that a device sends in an ordinary reply is hidden if [it looks like one](#what-is-left-out). Only its place and length stay.
- A recording of the manufacturer's app is cleaned while the file is being read. The original file stays where it was and is not copied.
- Report descriptors say which reports a device has. They are read without sending anything to it.
- Events name the key or button whose assignment changed, but not what was assigned to it.
- The journal and the raw recording live in memory. The recording reaches the disk only if you [save it](#save-the-raw-recording). The journal reaches the disk only in a saved report or in the description of a crash. The message of a crash loses everything it quotes, because that could be data from a device.
- Before a report reaches the file, the preview or the clipboard, NGineHub checks the finished text once more. Bytes that nothing explains are removed there.
- The preview shows the whole file. Read it before publishing.

## Report format

The file is plain UTF-8 text, so both people and [`scripts/report.py`](../scripts/report.py) can read it. The first line is `NGineHub report 2`. Header fields follow as `name: value`. Every section starts with a `[name]` line. Empty sections are omitted.

Times are seconds relative to the creation of the report, so `-12.345` means 12 seconds earlier. Devices are written as `VID:PID#n`, where `n` numbers identical devices from 1.

```text
NGineHub report 2
created: 2026-12-27T12:31:05Z
app: 0.4.0 release windows-x86_64 hub pl
system: Windows 11 25H2 26200.1234
uptime: 812

[problem]
kind: settings
device: 046D:C08B#1 G502 HERO
did: Changed DPI to 1600 and saved
happened: The value went back to 800
expected: 1600 stays

[findings]
vendor-app: G HUB is running and uses the same device (lghub_agent.exe)

[computer]
board: Gigabyte Technology Co., Ltd. | B550 AORUS ELITE V2
gpu: 10DE:2489 405E1458 NVIDIA GeForce RTX 3060 Ti

[devices]
046D:C08B#1 "G502 HERO Gaming Mouse" | lifengine: G502 HERO (mouse)
  if1 FF00:0002 release 2703 in 20 out 20 feature 0 reports i11 o11
    descriptor 06 00 FF 09 02 A1 01 85 11 75 08 95 13 15 00 26 FF 00 09 02 81 00 09 02 91 00 C0
1234:5678#1 "Example Keyboard" | not recognised
  if0 0001:0006 release 0100 in 9 out 2 feature 0 reports i00 o00

[programs]
lghub_agent.exe G HUB

[state]
shared rgb: on
openrgb: ready
engine logingine: 0.4.0, up 812

[pace]
logingine 046D:C08B#1 mouse: every 61.0, shortest 60.0, frames 1234, rate 16.4, skipped 3, replaced 0, late 1.2, latest 9.8, average 0.9, slowest 4.1

[events]
-12.345 device: 046D:C08B#1 read ok in 812 ms
-3.210 ! device: DpiStage(1) not confirmed: asked Number(1600), read Number(800)

[traffic 046D:C08B#1 if1 FF00:0002 logingine]
opened 1, sent 120, received 118, silent 2, failed 0, slowest 1.2
frames 1234, rate 16.4, average 0.9, slowest 4.1
quiet 11 ?20 :no-matching-request <100
-3.500 > 0.8 11 FF 08 3A 01 +15
-3.498 < 1.9 11 FF 08 3A +16
~ lights
-1.000 > 0.3 11 FF 07 1A ?20 :live-lights

[recording-info 046D:C08B]
tool: usbpcap, seconds 84
classes: safe 23, unrecognised 2, included 2, protected 1000+
left out: input-report <1000, no-matching-request <10, serial-number <10, other-device 1000+
group 1, at 3.120, requests 1
group 2, at 8.400, requests 12
step 1, at 3.050: DPI 1600 to 800
step 2, at 8.200: DPI 800 to 1600
changes: in the author's order, they may not match the groups
change 1: DPI 1600 to 800
change 2: DPI 800 to 1600

[recording 046D:C08B if1 usbpcap]
reports: described by the recording
descriptor 06 00 FF 09 02 A1 01 85 11 75 08 95 13 15 00 26 FF 00 09 02 81 00 09 02 91 00 C0
quiet 11 ?20 :no-matching-request <10
group 1, at 3.120
route > control 00
3.120 > 0.9 11 FF 0C 3A 00 03 20 +13
route < interrupt 82
3.123 < 0.0 11 FF 0C 3A 00 03 20 +13
group 2, at 8.400
8.400 > 0.9 11 FF 0C 3A 00 06 40 +13
8.402 < 0.0 11 FF 0C 3A 00 06 40 +13
repeated 9, lines 2
9.000 > 0.9 11 FF 04 1A +16
9.002 < 0.0 11 FF 04 1A 5A +15
9.500 > 0.9 11 FF 03 0A +16
9.502 < 0.0 11 FF 03 0A 01 ** ** ** ** ** ** C0 8B +7 :serial-number
9.600 > 0.9 11 FF 16 3A C1 5E D7 +13 :unrecognised
9.602 < 0.0 11 FF 16 3A C1 5E D7 +13 :unrecognised

[crash logingine]
…
```

A `traffic` line holds the time, direction, duration in milliseconds and the report. The first byte is the report number.

| Sign | Meaning |
|---|---|
| `>` `<` | output report, input report |
| `>f` `<f` | feature report written, feature report read |
| `+15` | fifteen more bytes, all zero |
| `-` | no reply within the time limit |
| `?8` | eight bytes that are not shown |
| `11 ?20` | the same, but the report number is known. The length includes it |
| `**` | one hidden byte in a report that is otherwise shown |
| `:macro` | [why](#what-is-left-out) some bytes are hidden. `:unrecognised` with all bytes means that the author added the packet |
| `! text` | the operation failed |
| `x3` | repeated three times |

In a `pace` line `every` is the intended time between frames and `shortest` the shortest one the device accepts. `skipped` counts the frames that came too late to be sent, `replaced` those a newer frame overtook. `late` is the delay that 99 of 100 frames stay within and `latest` the longest one. `average` and `slowest` say how long sending took. Times are in milliseconds.

`quiet 11 ?20 :no-matching-request <100` stands for fewer than a hundred reports with the number 11 and a length of 20 bytes. They have no lines of their own, because even the time of such a report could be the time of a key press. `quiet :after-key-press <100` has no length either.

After `~ lights` come the latest light frames, with the time rounded to a second. `rate` counts frames per second while an animation runs.

A `descriptor` line below an interface is its HID report descriptor in hexadecimal, up to 2048 bytes. `?N` at the end is the number of bytes left out. Linux gives the original descriptor. Windows does not, so there it is rebuilt from the data of the system, separately for each collection: the reports, their lengths and usages agree, but the bytes may differ from the original. A device that could not be opened has no such line. On Linux several collections share one descriptor, which is written below the first of them.

A `recording` section uses the same lines as `traffic`, but the times are seconds from the beginning of the recording, so they are positive. Light changes, reports without contents and unrecognised ones that the author did not add have a time rounded down to a second, so they can stand before others from the same second. A command without a report number starts with `00`, as in `hidapi`. The remaining lines describe the reports around them:

| Line | Meaning |
|---|---|
| `group 2, at 8.400` | commands after a pause of at least two seconds. The numbers are common to all interfaces of the device |
| `route > control 00` | from here on, reports with this sign use this transfer type and endpoint |
| `answers 3.200` | the next report answers the command sent at that time. Without this line it answers the latest one |
| `repeated 9, lines 2` | the next two lines came nine times in a row |
| `skipped 12` | twelve operations left out to save space |

The changes come from the author of the report. NGineHub writes them down in order, but it does not check whether they match the groups. A `step` line was marked during a live recording, so its time is on the same axis as the groups.

A few details for anyone who reads the file with a program:

- Lengths, times and counters are decimal. USB numbers, usage pages, `release` and the report numbers after `i`, `o` and `f` are hexadecimal.
- `in`, `out` and `feature` are lengths in bytes with the report number included. Zero means that the interface has no such reports. Three zeros mean that the system did not give the lengths.
- Two integrations that claim one device are separated by ` | `. A device that was unplugged is marked `no longer connected`.
- Parts of the computer have no USB number. They are listed in `computer` as `recognised`.
- Events from another NGine program start with its name, for example `logingine/device`. The window of a single brand is called `razer-window`, `steelngine-window` and so on.
- When the bytes are left out, a failed operation looks like `-3.000 >f 0.8 ?20 ! text`.
- `recording 046D:C08B if1 usbpcap unit 2` is the second of several identical devices. `ep02` instead of `if1` means that the recording does not say which interface the endpoint belongs to. `endpoint 82 matched by its reports` in the `reports` line means that NGineHub worked it out.
- A report that would be too long loses its oldest traffic first and then the descriptors. The header then has a `shortened` line.
- Sections, lines and header fields may be added later. A program should skip those it does not know.

## For maintainers

Assume that the author will not answer. One report should give a diagnosis and, for a protocol problem, a test. [`scripts/report.py`](../scripts/report.py) needs only Python 3.10 or newer. It reads a saved file or a whole issue copied into a text file. It treats the report as plain text and never runs or opens anything named in it.

| Command | Result |
|---|---|
| `python scripts/report.py FILE` | The problem, findings, errors around the last action, devices that did not reply, crashes, frame rate and the source files to check next |
| `… --traffic 046D:C08B` | The conversation as requests and replies, with the gaps between them and a mark at every request without a reply |
| `… --traffic "recording 046D:C08B"` | Only the recording of the manufacturer's app: its groups, the bytes that differ between them and a comparison with the requests NGineHub sends to the same interface |
| `… --fixture 046D:C08B` | One conversation as a recording for a test. `"recording 046D:C08B if1"` takes it from the manufacturer's app |
| `… --compare OTHER` | Differences from a report in which the same device works, with the first different request and reply |
| `… --json` | The same result for another program. It does not work with `--fixture` |

Add `--out PATH` to save the result as UTF-8. Redirection in Windows PowerShell can save UTF-16, which a Rust test cannot include. When a device has several conversations, give more of the section title, for example `--fixture "046D:C08B#1 if1"`.

The comparisons of a recording are a hint, not a decoded protocol. A changed byte can also be a counter or a checksum, so check it in more than one group before you write code. The code still needs a test on the device.

The diagnosis also reads the report descriptors and lists the reports of each collection. `vendor-defined` marks those that usually carry the settings.

The diagnosis looks up every USB number in the source and names the catalogue line. `perhaps` means that the product number was found, but the vendor number is not written next to it. `not in our source` means a new model or a device that is recognised in another way, for example by its QMK collection.

After changing the report, regenerate the example with `UPDATE_REPORT=1 cargo test --locked -p ngine-ui --lib report::` and run `python -B -m unittest discover -s scripts`. The second command checks that the script still reads it.

### How private data is recognised

[`privacy`](../core/runtime/src/privacy.rs) decides about every HID report from every source: the journal, a recording from a file and a live recording. There is no other list of exceptions.

1. The report descriptor of the whole interface says which reports may hold input. Those are dropped first, before anything looks at their contents.
2. A table of known protocols in [`policy.rs`](../core/runtime/src/privacy/policy.rs) says what a command means and where its private data is.
3. Text that looks like a serial number is hidden, and a known serial number also when it is packed two digits to a byte.
4. An unknown command or a light change within two seconds after a key press of the same device is dropped, with its reply.
5. Everything else is `Conditional` if it cannot be input, and `Forbidden` if it can.

| Class | In code | Way to the report |
|---|---|---|
| Safe | `Verdict::Safe`, private fields already removed | always |
| Conditional | `Verdict::Conditional`, only a `Store` takes its bytes | `Store::agree`, once per report |
| Forbidden | `Verdict::Forbidden`, a reason and a length without any bytes | none |

The journal has no `Store`, so an unknown command of our own program leaves only its number and length there. To see it whole, add the protocol to the table.

To add a protocol:

1. Copy the entry of a similar device in `policy.rs` and add it to `TABLE`. `source` is the file in this repository that the description comes from. Do not copy a rule from another project without a source file here.
2. Limit the entry to the models and collections that really use it. `ids`, `length` and `marks` say what a command looks like, and `echo` which bytes of it come back in the answer. One byte is not enough, because a key press could start with the same one.
3. Write the rules. The first one that fits wins.
   - Showing needs a byte that our code knows. `keep(…, 8)` stands for the first eight, `only(…, &[(0, 6), (8, 9)])` for these places, and `Known` for addresses in the memory of the device. Other bytes are hidden unless they are zero.
   - Hiding needs less. `Cut(8, Buttons)` leaves the first eight bytes, `Mask(&[(5, 9)], Serial)` hides four bytes from the fifth, `Drop` leaves nothing. Such a rule also works when the report number, the length, `marks` or the way it was sent do not match, or when nothing describes the collection. Then the whole report is dropped.
   - Use `light` for a light setting without a key number. An effect that reacts to keys could send it.
   - Leave out what you are not sure of: the author of a report can then add it.
4. Use `proof` only if another protocol of the same vendor would otherwise be hidden. [`table.rs`](../core/runtime/src/privacy/tests/table.rs) changes every condition of every rule and lists the few cases in which private data could then be added by the author.
5. Add a line to `EXAMPLES` in [`rules.rs`](../core/runtime/src/privacy/tests/rules.rs), best with private data (`BB`) in the command. The test also fails if an entry has no example.
6. If the device has macros, names or serial numbers, add a conversation to [`corpus.rs`](../core/runtime/src/privacy/tests/corpus.rs). The same planted data then goes through the journal, a crash file, both recording programs, a live recording and the finished report. Every conversation has two versions that differ only in private data, and the reports from both must be identical.

Positions count from the report number. A command without one starts with `00`, as in `hidapi`.

### Turn a recording into a test

`Replay` in [`trace/replay.rs`](../core/runtime/src/trace/replay.rs) plays the device from the report. [`HidDevice::replay`](../core/runtime/src/hid/device.rs) wraps it in the type that the integrations already use, so the test runs the real protocol code without hardware.

1. Save the recording with `--fixture 1044:7A35 --out PATH`.
2. Keep only the exchange that matters. Remove private data as described in [Contributing](../CONTRIBUTING.md#work-from-a-problem-report).
3. Call the function that failed for the author and check its result. The test should fail before the fix.

This test from [`k9.rs`](../integrations/gigabyte/src/k9.rs) covers a keyboard that first repeats an old command and is then unplugged:

```rust
let report = "\
[traffic 1044:7A35#1 if0 FF02:0001 nginehub]
-1.000 >f 0.6 00 14 00 06 01 02 03 00 DF
-0.899 <f 0.4 00 08 +7
-0.897 <f 0.4 00 14 +7
-0.896 >f 0.6 00 08 00 02 08 1E 06 00 C9 ! The device is not connected.
";
let mut keyboard = HidDevice::replay(Replay::from_report(report, "1044:7A35").unwrap());
let light = Light {
    effect: Effect::Breathing,
    colour: Rgb(1, 2, 3),
    ..Light::UNKNOWN
};
assert_eq!(apply(&mut keyboard, light), Err(Error::Unavailable));
assert_eq!(keyboard.left(), 0);
```

Put a longer recording in a text file beside the test and load it with `include_str!`.

- `Replay::from_report` takes the first `traffic` or `recording` section whose title contains the given text. Use `recording 046D:C08B` for the manufacturer's app. Events without contents are skipped there. It returns `None` if that section has no conversation. Light frames are skipped.
- Every report the code sends must match the recording byte for byte, including the zeros at the end. Only bytes written as `**` are not compared. In a reply the code receives `2A` in their place. A difference stops the test and prints both reports.
- Replies come back in the recorded order. If the next recorded operation is not a reply of the expected kind, the code sees silence. Replies it did not read are skipped at the next request.
- A recorded failure returns as an error with the same text.
- `left()` is the number of operations that were not played. Zero means that the code went through the whole conversation.

A fix often changes what the program sends. Then edit the recording to match the documented protocol and say so in the test, because the edited part no longer comes from a real device.
