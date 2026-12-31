import contextlib
import io
import json
from pathlib import Path
import re
import tempfile
import unittest
from unittest import mock

import report


ROOT = Path(__file__).resolve().parents[1]
GUIDE = ROOT / "docs/diagnostics.md"
GENERATED = ROOT / "scripts/testdata/report.txt"
SOURCE = report.Source()

SMALL = """\
NGineHub report 2
app: 0.4.0 release windows-x86_64 hub en

[problem]
kind: settings
device: 1234:5678#1 Mouse

[devices]
1234:5678#1 "Mouse" | not recognised
  if0 FF00:0001 release 0100 in 8 out 8 feature 0 reports i01 o01

[events]
-9.000 device: 1234:5678#1 read ok in 5 ms
-2.000 ! device: not confirmed x3

[traffic 1234:5678#1 if0 FF00:0001 nginehub]
opened 1, sent 3, received 1, silent 1, failed 1, slowest 0.5
-3.000 > 0.5 01 02 +6
-2.990 < 1.0 01 AA +6
-2.500 > 0.5 01 03 +6
-2.400 < 250.0 - x2
-1.000 > 0.1 01 04 ! gone
"""


def example() -> str:
    return re.search(r"```text\n(NGineHub report .*?)```", GUIDE.read_text(encoding="utf-8"), re.S)[1]


def visible(text: str) -> bool:
    """Only printable characters and line feeds."""
    return all(character == "\n" or character.isprintable() for character in text)


class Files(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def save(self, text: str | bytes, name: str = "report.txt") -> str:
        path = self.folder / name
        path.write_bytes(text if isinstance(text, bytes) else text.encode())
        return str(path)

    def run_tool(self, *arguments: str) -> tuple[int, str, str]:
        out, errors = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(errors):
            code = report.main(list(arguments))
        return code, out.getvalue(), errors.getvalue()


class Diagnosis(Files):
    def test_the_example_from_the_documentation_leads_to_the_right_files(self):
        found = report.diagnose(report.Report(example()), SOURCE)
        self.assertEqual(found["device"]["id"], "046D:C08B#1")
        self.assertEqual(found["notes"], [])
        self.assertEqual(len(found["findings"]), 1)
        known, unknown = found["devices"]
        self.assertEqual(known["source"][0]["file"], "integrations/life/core/src/catalog.rs")
        self.assertIn("0xc08b", known["source"][0]["code"])
        self.assertEqual(unknown["source"], [])
        self.assertEqual(found["action"]["time"], -13.157)
        self.assertEqual([error["after_action"] for error in found["errors"]], [9.947])
        self.assertEqual(found["silent"][0]["silent"], 2)
        self.assertEqual(found["speed"][0]["rate"], 16.4)
        self.assertIn("skipped 3", found["pace"][0])
        self.assertIn(found["pace"][0], "\n".join(report.show_diagnosis(found)))
        steps = "\n".join(found["next"])
        for file in ("integrations/life/device/src/hidpp.rs", "docs/review-life.md"):
            self.assertIn(file, steps)
            self.assertTrue((ROOT / file).is_file())

    def test_errors_are_ordered_around_the_last_action(self):
        found = report.diagnose(report.Report(SMALL), SOURCE)
        self.assertEqual([error["after_action"] for error in found["errors"]], [7.005, 8.005])
        self.assertIn("not confirmed x3", found["errors"][0]["event"])
        self.assertIn("gone", found["errors"][1]["event"])
        text = "\n".join(report.show_diagnosis(found))
        self.assertLess(text.index("action  device"), text.index("+7.005"))

    def test_an_error_inside_a_failed_save_comes_after_its_start(self):
        text = SMALL.replace("-2.000 ! device: not confirmed x3", """\
-2.100 ! device: not confirmed
-2.050 scan: 1 devices
-2.000 ! logingine/device: 1234:5678#1 save failed in 500 ms with NotConfirmed: Rate""")
        found = report.diagnose(report.Report(text), SOURCE)
        self.assertEqual(found["action"]["time"], -2.5)
        self.assertEqual([error["after_action"] for error in found["errors"]], [0.4, 0.5, 1.5])

    def test_without_a_click_the_last_thing_that_worked_is_shown(self):
        text = SMALL.replace("device: 1234:5678#1 read ok in 5 ms", "scan: 1 devices")
        self.assertEqual(report.diagnose(report.Report(text), SOURCE)["action"]["event"], "scan: 1 devices")
        self.assertIsNone(report.diagnose(report.Report("NGineHub report 2\n"), SOURCE)["action"])

    def test_a_request_longer_than_the_interface_takes_is_pointed_out(self):
        text = SMALL.replace("01 02 +6", "01 02 +62").replace("01 03 +6", "07 03 +6")
        steps = "\n".join(report.diagnose(report.Report(text), SOURCE)["next"])
        self.assertIn("sent 64 bytes with >, the interface takes 8", steps)
        self.assertIn("report 07 with > is not on the interface's list", steps)
        text = SMALL.replace("-3.000 >", "-3.000 >f")
        steps = "\n".join(report.diagnose(report.Report(text), SOURCE)["next"])
        self.assertIn("used >f, but the interface has no feature reports", steps)
        # Without the lengths nothing is certain.
        text = text.replace("in 8 out 8", "in 0 out 0").replace(" reports i01 o01", "")
        self.assertNotIn("the interface", "\n".join(report.diagnose(report.Report(text), SOURCE)["next"]))

    def test_a_crash_shows_the_cause_and_our_own_code(self):
        crash = """
[crash steelngine]
steelngine 0.4.0 windows-x86_64
base 0x7ff600000000
thread 'main' panicked at core\\runtime\\src\\trace.rs:12:5:
index out of bounds
   0: 0x7ff600001234 - <unknown>
             at /rustc/abc/library/std/src/panicking.rs:1
             at core\\runtime\\src\\trace.rs:12:5
[not a section]
[crash logingine]
second
"""
        parsed = report.Report(SMALL + crash)
        first, second = parsed.crashes
        self.assertEqual((first.program, first.cause), ("steelngine", "index out of bounds"))
        self.assertEqual(first.frames, ["steelngine+0x1234", "core\\runtime\\src\\trace.rs:12:5"])
        self.assertEqual(second.cause, "second")
        steps = report.diagnose(parsed, SOURCE)["next"]
        self.assertIn("The crash points to core/runtime/src/trace.rs:12.", steps)

    def test_a_pasted_summary_has_failures_without_bytes(self):
        text = SMALL[:SMALL.index("-3.000 >")] + "-1.000 >f 0.1 ?20 ! gone\n"
        parsed = report.Report(text)
        self.assertEqual(parsed.traffic[0].ops[0].payload(), "?20 ! gone")
        found = report.diagnose(parsed, SOURCE)
        self.assertIn(">f ?20 ! gone", found["errors"][-1]["event"])
        self.assertIn("Look for the saved file", found["next"][-1])
        code, _, errors = self.run_tool(self.save(text), "--fixture", "1234:5678")
        self.assertEqual(code, 1)
        self.assertIn("Look for the saved file", errors)

    def test_a_part_of_the_computer_has_a_name_instead_of_a_number(self):
        text = SMALL.replace("1234:5678#1 Mouse", "gigabyte B550 AORUS ELITE V2")
        steps = report.diagnose(report.Report(text), SOURCE)["next"]
        self.assertIn("Integration: integrations/gigabyte", steps)

    def test_receiver_filter_before_explicit_vendor_does_not_change_vid(self):
        for pid in ("f524", "f526"):
            self.assertTrue(any(hit.file.startswith("integrations/aim/") and hit.is_certain
                                for hit in SOURCE.find("3554:" + pid)))
            self.assertFalse(SOURCE.find("f527:" + pid))

    def test_aim_explicit_usb_pairs_include_new_families_even_before_rule_regeneration(self):
        for number in ("3554:FB35", "3554:FB36", "3554:F521", "3554:FB56", "33E4:3854",
                       "3151:402A", "3434:D060", "3057:2001", "361D:0100", "36A7:A883"):
            with self.subTest(number=number):
                self.assertTrue(any(hit.file == "integrations/aim/src/catalog.rs" and hit.is_certain
                                    for hit in SOURCE.find(number)))

    def test_a_device_claimed_by_two_integrations(self):
        text = SMALL.replace("| not recognised", "| dark: KD98 (keyboard) | nubi: NK68 (keyboard)")
        self.assertEqual(report.Report(text).devices[0].integrations, ["dark", "nubi"])

    def test_keyboard_family_ranges_include_variants_but_exclude_gaps(self):
        for pid in ("0b01", "0e25", "0ea2", "1012", "0e23", "0ea5", "1014"):
            rows = [p for p in SOURCE.find("3434:" + pid) if p.file.endswith("via/src/keychron.rs")]
            self.assertEqual(bool(rows), pid not in ("0e23", "0ea5", "1014"), pid)

    def test_every_model_with_a_linux_rule_is_found_in_the_source(self):
        rules = (ROOT / "packaging/linux/70-nginehub.rules").read_text(encoding="utf-8")
        rule = re.compile(r'idVendor\}=="(\w{4})", ATTRS\{idProduct\}=="([\w|]+)"')
        models = {f"{vid}:{pid}" for vid, pids in rule.findall(rules) for pid in pids.split("|")}
        self.assertGreater(len(models), 500)
        self.assertEqual([model for model in sorted(models) if not SOURCE.find(model)], [])

    def test_explicit_hidraw_grants_do_not_imply_a_dedicated_driver(self):
        found = report.diagnose(report.Report(SMALL.replace("1234:5678", "3938:1162")), SOURCE)
        text = "\n".join(report.show_diagnosis(found))
        self.assertIn("Linux hidraw permission", text)
        self.assertIn("OpenRGB", text)
        self.assertNotIn("Integration: hub/tests", text)
        self.assertNotIn("did not recognise it", text)
        self.assertFalse(SOURCE.find("27B8:1162"))

    def test_a_shared_product_number_does_not_match_another_vendor(self):
        self.assertTrue(SOURCE.find("331A:500E"))
        self.assertEqual(SOURCE.find("046D:500E"), [])

    @unittest.skipUnless(GENERATED.is_file(), "the hub has not generated its example yet")
    def test_the_report_written_by_the_app_is_understood(self):
        text = GENERATED.read_text(encoding="utf-8")
        parsed = report.Report(text)
        self.assertEqual(parsed.notes, [])
        self.assertTrue(parsed.app_version and parsed.problem and parsed.devices and parsed.events)
        found = report.diagnose(parsed, SOURCE)
        self.assertTrue(found["device"] and found["next"])
        # The description of a crash has its own copy of the traffic.
        written = [line for line in text.partition("\n[crash ")[0].splitlines() if re.match(r"-?[\d.]+ [<>]f? ", line)]
        read = sum(len(traffic.ops) + len(traffic.lights) for traffic in parsed.traffic)
        read += sum(len(recording.ops) for recording in parsed.recordings)
        self.assertEqual(read, len(written))
        recording = parsed.recordings[0]
        self.assertEqual([len(group.ops) for group in recording.groups], [15, 8])
        self.assertEqual((len(recording.quiet), len(parsed.steps())), (1, 2))
        # Every reason the app wrote has an explanation here.
        self.assertEqual({op.reason for op in recording.ops} - {"", *report.REASONS}, set())
        self.assertEqual((recording.model, recording.place, recording.unknown), ("046D:C08B", "if1", 0))


class Conversation(Files):
    def test_lines_are_read_like_in_the_app(self):
        # The same lines as in core/runtime/src/trace/tests.rs.
        for line in ("-1.000 > 0.8 10 FF 00 1A +3", "-0.905 < 10.0 - x2", "-0.800 < 0.0 +8",
                     "-0.700 >f 0.0 03 01 ! gone now", "0.000 < 0.0 ?4", "1.002 < 0.0 11 ?20",
                     "2.000 < 0.0 02 ** ** 00 ** +3 :serial-number", "2.000 > 0.5 00 2A ?65 :key-assignment",
                     "2.000 > 0.5 07 21 :unrecognised ! gone x3"):
            op = report.parse_op(line)
            count = f" x{op.repeats}" if op.repeats > 1 else ""
            self.assertEqual(f"{op.age:.3f} {op.sign} {op.took:.1f} {op.payload()}{count}", line)
        self.assertEqual(report.parse_op("-1.000 > 0.8 10 FF 00 1A +3").length, 7)
        for other in ("", "opened 3, sent 4", "-1.0 ? 0.1 00", "-1.0 > 0.1 0G", "-1.0 > 0.1 :A b", "-1.0 > 0.1 +" + "9" * 5000):
            self.assertIsNone(report.parse_op(other), other[:40])

    def test_requests_are_paired_with_replies(self):
        lines = ("-9 > 0.1 01", "-8 < 0.1 01 AA", "-7 < 0.1 01 BB", "-6 > 0.1 02", "-5 < 9.0 -", "-4 > 0.1 03",
                 "-3 >f 0.1 05", "-2 <f 0.1 05 07")
        found = report.pair([report.parse_op(line) for line in lines])
        self.assertEqual([len(exchange.replies) for exchange in found], [2, 1, 0, 1])
        self.assertEqual([exchange.problem for exchange in found], ["", "no reply", "reply not read", ""])
        alone = report.pair([report.parse_op(line) for line in ("-3 <f 0.1 05 07", "-2 <f 0.1 06 ! gone")])
        self.assertEqual([exchange.problem for exchange in alone], ["", "failed"])

    def test_the_listing_shows_gaps_and_missing_replies(self):
        path = self.save(SMALL)
        code, out, _ = self.run_tool(path, "--traffic", "1234:5678")
        self.assertEqual(code, 0)
        rows = [line.split() for line in out.splitlines() if re.match(r"\s*-\d", line)]
        # From the end of the request at -2.9995 to the reply at -2.990.
        self.assertEqual(rows[1][:3], ["-2.990", "9.5", "<"])
        self.assertIn("-2.500", rows[2])
        self.assertEqual(rows[2][-3:], ["<-", "no", "reply"])
        self.assertEqual(rows[4][-2:], ["<-", "failed"])
        self.assertIn("requests 3, without a reply 2, reply not read 0", out)
        # The device is optional, so the file may come last.
        self.assertEqual(self.run_tool("--traffic", path)[1], out)

    def test_a_fixture_is_the_section_without_light_frames(self):
        path = self.save(example())
        code, out, errors = self.run_tool(path, "--fixture", "046d:c08b")
        self.assertEqual(code, 0)
        start = example().index("[traffic")
        self.assertEqual(out, example()[start:example().index("~ lights")])
        self.assertIn("Remove macros", errors)
        copy = self.folder / "copy.txt"
        self.assertEqual(self.run_tool(path, "--fixture", "046D:C08B", "--out", str(copy))[1], "")
        self.assertEqual(copy.read_bytes(), out.encode())

    def test_one_of_several_conversations_can_be_chosen(self):
        second = SMALL[SMALL.index("[traffic"):].replace("if0", "if2")
        path = self.save(SMALL + "\n" + second)
        _, out, errors = self.run_tool(path, "--fixture", "1234:5678")
        self.assertIn("if0", out)
        self.assertIn("1234:5678#1 if2", errors)
        self.assertTrue(self.run_tool(path, "--fixture", "1234:5678#1 if2")[1].startswith("[traffic 1234:5678#1 if2"))
        code, out, errors = self.run_tool(path, "--fixture", "9999:0000")
        self.assertEqual((code, out), (1, ""))
        self.assertIn("1234:5678#1 if0", errors)


class Recordings(Files):
    def recording(self) -> report.Recording:
        return report.Report(example()).recordings[0]

    def test_replies_belong_to_their_requests(self):
        lines = ("group 1, at 1.000", "route > interrupt 03", "1.000 > 0.1 00 01 07 01", "1.000 > 0.1 00 01 07 02",
                 "route < interrupt 82", "answers 1.000", "1.005 < 0.0 01 07 02 BB", "1.006 < 0.0 ?4",
                 "answers 1.000", "1.007 < 0.0 01 07 01 AA", "skipped 5")
        recording = report.Recording.parse("1234:5678 if1 usbmon unit 2", list(lines))
        group = recording.groups[0]
        first, second, event = group.exchanges()
        self.assertEqual([op.payload() for op in first.replies], ["01 07 01 AA"])
        self.assertEqual([op.payload() for op in second.replies], ["01 07 02 BB"])
        self.assertIsNone(event.request)
        self.assertEqual({op.route for op in group.ops}, {"interrupt 03", "interrupt 82"})
        self.assertEqual(group.notes, {5: ["5 operations left out by the app"]})
        self.assertEqual((recording.place, recording.unknown), ("if1", 0))

    def test_groups_show_which_bytes_changed(self):
        found = report.group_differences(self.recording())
        self.assertEqual(found[0]["groups"], [1, 2])
        self.assertIn("byte 5: 03 to 06, byte 6: 20 to 40, bytes 5 and 6 together: 800 to 1600", found[0]["changed"])
        self.assertEqual([row["changed"] for row in found[1:]], ["a new command"] * 3)

    def test_the_vendor_is_compared_with_our_own_requests(self):
        ours = "\n".join(("-3 > 0.1 11 FF 0C 3A 00 03 20 +13", "-2 > 0.1 11 FF 04 1A 01 +15", "-1 > 0.1 11 FF 77 88 99"))
        traffic = report.Traffic.parse("046D:C08B#1 if1 FF00:0002 lifengine", ours.splitlines())
        found = report.against_ours(self.recording(), [traffic])
        self.assertEqual(found["same"], ["> 11 FF 0C 3A 00 03 20"])
        self.assertEqual([row["changed"] for row in found["different"]][1], "byte 4: 01 to 00")
        self.assertEqual(found["only_ours"], ["> 11 FF 77 88 99"])
        elsewhere = report.Traffic.parse("046D:C08B#1 if2 FF00:0002 lifengine", ours.splitlines())
        self.assertIsNone(report.against_ours(self.recording(), [elsewhere]))

    def test_the_listing_explains_the_recording(self):
        path = self.save(example())
        code, out, errors = self.run_tool(path, "--traffic", "recording 046d:c08b")
        self.assertEqual((code, errors), (0, ""))
        self.assertTrue(out.startswith("[recording 046D:C08B if1 usbpcap]"))
        for text in ("FF00:0002 vendor-defined: in 11 (20 bytes), out 11 (20 bytes)",
                     "Group 2, at 8.400, perhaps: DPI 800 to 1600", "3.050 ===== DPI 1600 to 800\nGroup 1",
                     "Only counted: fewer than 10, report 11, 20 bytes: a vendor report nobody asked for",
                     "unrecognised, 2 times: a command NGineHub does not know",
                     "the next 2 lines came 9 times in a row", "What the manufacturer's app sends and what we send",
                     "11 FF 03 0A 01 ** **"):
            self.assertIn(text, out)
        both = json.loads(self.run_tool(path, "--traffic", "046D:C08B", "--json")[1])
        self.assertEqual(["recording" in one for one in both], [False, True])
        self.assertEqual(both[1]["groups"][1]["exchanges"][0]["replies"][0]["report"], "11 FF 0C 3A 00 06 40 +13")

    def test_a_recording_can_become_a_fixture(self):
        path = self.save(example())
        code, out, _ = self.run_tool(path, "--fixture", "recording 046D:C08B")
        self.assertEqual(code, 0)
        self.assertTrue(out.startswith("[recording 046D:C08B if1 usbpcap]"))
        self.assertTrue(out.endswith("11 FF 16 3A C1 5E D7 +13 :unrecognised\n"))
        generated = self.save(GENERATED.read_text(encoding="utf-8"))
        code, fixture, _ = self.run_tool(generated, "--fixture", "recording 046D:C08B")
        self.assertEqual(code, 0)
        self.assertIn("repeated 9, lines 2\n9.000 >", fixture)

    def test_a_failed_operation_has_a_separate_repeat_count(self):
        op = report.parse_op("2.000 > 0.5 07 21 :unrecognised ! gone x3")
        self.assertEqual((op.error, op.repeats), ("gone", 3))
        for suffix in ("x3 offline", "xyz", "x4294967296"):
            op = report.parse_op(f"2.000 > 0.5 07 21 ! gone {suffix}")
            self.assertEqual((op.error, op.repeats), ("gone " + suffix, 1))

    def test_a_reply_with_a_private_end_is_not_an_event(self):
        lines = ("1.000 > 0.1 00 05 00 02 03 ?33 :key-assignment", "1.002 < 0.0 05 00 02 03 ?32 :key-assignment",
                 "1.100 > 0.1 11 FF 0D 5A +16", "1.102 < 0.0 11 ?20 :onboard-memory", "1.200 < 0.0 11 ?20")
        group = report.Recording.parse("1234:5678 if1 usbpcap", list(lines)).groups[0]
        self.assertEqual([len(exchange.ops) for exchange in group.exchanges()], [2, 2, 1])

    def test_commands_left_out_of_a_recording_say_what_to_ask_for(self):
        def advice(text: str) -> str:
            steps = report.diagnose(report.Report(text), SOURCE)["next"]
            return "\n".join(step for step in steps if "Ask for a new recording" in step)

        self.assertEqual(advice(example()), "")
        for counts, words in (("function-not-seen 1000+", "so most of its commands were left out"),
                              ("function-not-seen <10", "so some of its commands were left out"),
                              ("sound <10, after-key-press <1000", "without typing on it")):
            self.assertIn(words, advice(example().replace("left out: ", f"left out: {counts}, ", 1)))
        # Nothing else is left of the recording.
        empty = re.sub(r"requests \d+", "requests 0", example())
        self.assertIn("most of its", advice(empty.replace("left out: ", "left out: function-not-seen <10, ", 1)))

    def test_counted_reports_have_no_lines(self):
        for line, words in (("quiet 11 ?20 :no-matching-request <100", "fewer than 100, report 11, 20 bytes"),
                            ("quiet ?8 :input-report 1000+", "at least 1000, without a known number, 8 bytes"),
                            ("quiet :after-key-press <10", "fewer than 10, without a known number: sent just after"),
                            ("quiet ?8 :something-new <10", "8 bytes: something-new")):
            self.assertIn(words, report.quiet(line))
        for line in ("quiet", "quiet 11 ?20 <100", "quiet 1G ?20 :sound <10", "-1.0 < 0.0 11 ?20"):
            self.assertEqual(report.quiet(line), "")
        talk = report.Traffic.parse("1234:5678#1 if0", ["quiet ?8 :input-report <10", "-1 > 0.1 01"])
        self.assertEqual((len(talk.quiet), len(talk.ops), talk.unknown), (1, 1, 0))
        self.assertIn("Only counted: fewer than 10", "\n".join(report.show_traffic(talk)))

    def test_masked_bytes_are_not_a_difference(self):
        ours, theirs = (report.parse_op(f"1 > 0.1 {data}") for data in ("01 ** ** 04", "01 07 08 05"))
        self.assertEqual(ours.different(theirs), [3])
        self.assertEqual(report.changed_bytes(ours, theirs), "byte 3: 04 to 05")
        self.assertTrue(report.alike("01 ** +3", "01 7F +3"))
        self.assertFalse(report.alike("01 ** +3", "02 7F +3"))
        other = SMALL.replace("01 AA +6", "01 ** +6")
        found = report.compare(report.Report(SMALL), report.Report(other))
        self.assertNotIn("reply", found["traffic"][0])

    def test_descriptors_are_decoded(self):
        device = report.Report(example()).devices[0]
        self.assertEqual(report.declared(device.interfaces[0].descriptor),
                         ["FF00:0002 vendor-defined: in 11 (20 bytes), out 11 (20 bytes)"])
        keyboard = bytes.fromhex("05010906A10105071900296595087508 8100C0")
        self.assertEqual(report.declared(keyboard), ["0001:0006 keyboard: in 00 (9 bytes)"])
        # A damaged descriptor from a stranger never stops the script.
        for length in range(len(keyboard)):
            self.assertIsInstance(report.declared(keyboard[:length]), list)
        self.assertEqual(report.declared(b"\xb4\xc0\xfe")[-1:], ["the descriptor is not complete"])


class Comparison(Files):
    def test_compares_every_non_silent_reply(self):
        first = SMALL.replace("01 AA +6\n", "01 AA +6\n-2.988 < 0.5 -\n-2.980 < 0.6 01 44 +6\n")
        for second, expected in (("55", "01 55 +6"), ("**", None), ("", "no reply")):
            other = first.replace("-2.980 < 0.6 01 44 +6\n", f"-2.980 < 0.6 01 {second} +6\n" if second else "")
            found = report.compare(report.Report(first), report.Report(other))
            text = "\n".join(report.show_comparison(found, ("first", "other")))
            if expected is None:
                self.assertNotIn("reply", found["traffic"][0])
                self.assertIn("The same requests and replies", text)
            else:
                reply = found["traffic"][0]["reply"]
                self.assertEqual((reply["index"], reply["this"], reply["other"]), (2, "01 44 +6", expected))
                self.assertNotIn("The same requests and replies", text)
                self.assertIn("reply 2", text)

    def test_the_same_report_has_no_differences(self):
        found = report.compare(report.Report(SMALL), report.Report(SMALL))
        self.assertEqual((found["header"], found["same_devices"]), ({}, []))
        self.assertEqual(found["traffic"], [{"device": "1234:5678 if0 FF00:0001", "compared": [3, 3], "common": True}])

    def test_differences_that_explain_why_it_works_elsewhere(self):
        other = SMALL.replace("app: 0.4.0", "app: 0.3.9").replace("release 0100", "release 0200")
        other = other.replace("01 AA +6", "01 AB +6").replace("-1.000 > 0.1 01 04 ! gone", "-1.000 > 0.1 01 05 +6")
        # An earlier start of the other recording is not a difference.
        other = other.replace("-3.000 >", "-4.000 > 0.1 09\n-3.000 >")
        other += "\n[findings]\nudev: no access\n"
        code, out, _ = self.run_tool(self.save(SMALL), "--compare", self.save(other, "other.txt"), "--json")
        found = json.loads(out)
        self.assertEqual(code, 0)
        self.assertEqual(found["header"]["app"][1].split()[0], "0.3.9")
        self.assertEqual(found["findings"]["other"], ["udev: no access"])
        self.assertIn("release 0200", found["same_devices"][0]["interfaces"]["other"][0])
        traffic = found["traffic"][0]
        self.assertEqual(traffic["reply"], {"request": "01 02 +6", "this": "01 AA +6", "other": "01 AB +6"})
        self.assertEqual(traffic["request"], {"this": "01 04 ! gone", "other": "01 05 +6"})
        text = self.run_tool(self.save(SMALL), "--compare", self.save(other, "other.txt"))[1]
        self.assertIn("First different reply, first at byte 1, to 01 02 +6", text)


class Untrusted(Files):
    def test_a_report_pasted_into_an_issue(self):
        around = f"### Report\n\n```text\n{SMALL}```\n\n### Screenshot\n\n[events]\n-1.0 ! fake: after the fence\n"
        self.assertEqual(vars(report.Report(around))["events"], report.Report(SMALL).events)
        quoted = "Someone wrote:\n" + "".join(f"> {line}\n".replace("> \n", ">\n") for line in SMALL.split("\n"))
        for text in (around, quoted, "Hello\n\n" + SMALL.replace("\n", "\r\n"), "\ufeff" + SMALL):
            with self.subTest(text[:20]):
                parsed = report.Report(text)
                self.assertEqual(parsed.chosen, "1234:5678#1")
                self.assertEqual(len(parsed.traffic[0].ops), 5)
                self.assertEqual(len(parsed.devices[0].interfaces), 1)

    def test_unknown_sections_lines_and_fields_are_skipped(self):
        text = SMALL.replace("report 2", "report 3")
        text = text.replace("[events]", "[weather today]\nrain\n[events]\nstrange line")
        text = text.replace("opened 1", "warmed up 7, opened 1") + "-0.5 >> 0.1 01 02\n"
        parsed = report.Report(text)
        self.assertEqual(len(parsed.events), 2)
        self.assertEqual(parsed.traffic[0].stats["warmed up"], 7)
        self.assertEqual(len(parsed.traffic[0].ops), 5)
        notes = "\n".join(parsed.notes)
        for expected in ("format 3", "[weather]", "Lines not understood: 2"):
            self.assertIn(expected, notes)

    def test_only_the_first_line_is_required(self):
        code, out, _ = self.run_tool(self.save("NGineHub report 2\n"))
        self.assertEqual(code, 0)
        self.assertIn("No errors recorded", out)

    def test_control_characters_never_reach_the_terminal(self):
        evil = "\x1b[2J\x1b]0;title\x07\x9b31m\u202egnp.exe\u2066\x00\x08\r\x1bcend\u2028[events]"
        text = SMALL.replace("not confirmed", f"not confirmed {evil}").replace('"Mouse"', f'"{evil}"')
        text = text.replace("! gone", f"! {evil}").replace("app: 0.4.0", f"app: 0.4.0{evil}")
        text += f"[crash {evil}]\nthread panicked at {evil}/src/x.rs:1:2:\n{evil}\n[{evil}]\n"
        path = self.save(text)
        for arguments in ((), ("--json",), ("--traffic",), ("--traffic", "--json"), ("--fixture", "1234:5678"),
                          ("--compare", self.save(SMALL, "other.txt")), ("--fixture", "9999:0000")):
            with self.subTest(arguments):
                _, out, errors = self.run_tool(path, *arguments)
                self.assertTrue(out or errors)
                self.assertTrue(visible(out + errors), ascii(out + errors))
        self.assertIn("gnp.exe", self.run_tool(path)[1])

    def test_answers_cannot_pretend_to_be_sections(self):
        text = SMALL.replace("kind: settings", "kind: settings\ndid: [traffic 1234:5678#1] -1 > 0.1 01")
        self.assertEqual(len(report.Report(text).traffic), 1)

    def test_huge_input_is_cut_and_does_not_hang(self):
        long = [
            '1234:5678 "' + " " * 200_000 + "x", "[" + "a " * 100_000, "-1.0 " + "a" * 200_000,
            "-1.0 > 0.1 " + "01 " * 100_000, "a" * 200_000 + " 1", "\x1b[" * 100_000, "[" * 100_000,
        ]
        text = SMALL.replace("[events]", "\n".join(long) + "\n[events]") + "\n".join(long)
        text += "\n" + "-1.0 > 0.1 01\n" * 6000
        parsed = report.Report(text)
        self.assertLessEqual(len(parsed.traffic[0].ops), report.MAX_OPS)
        report.show_diagnosis(report.diagnose(parsed, SOURCE))
        report.compare(parsed, parsed)

    def test_other_files_are_refused_with_code_2(self):
        with mock.patch.object(report, "MAX_FILE", 100):
            code, _, errors = self.run_tool(self.save(SMALL))
        self.assertEqual(code, 2)
        self.assertIn("larger than", errors)
        old = "NGineHub diagnostics v1\napp=0.4.0"
        for text in ("", "hello\n", old, b"\xff\xfe\x00\xd8", bytes(range(256))):
            code, out, errors = self.run_tool(self.save(text))
            self.assertEqual((code, out), (2, ""))
            self.assertIn("is not a report", errors)
        self.assertIn("older version", self.run_tool(self.save(old))[2])
        self.assertEqual(self.run_tool(str(self.folder / "missing.txt"))[0], 2)
        self.assertEqual(self.run_tool(self.save(SMALL.encode("utf-16")))[0], 0)


if __name__ == "__main__":
    unittest.main()
