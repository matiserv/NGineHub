"""Turn an NGineHub problem report into a diagnosis, a readable conversation or a test recording.

The format is described in docs/diagnostics.md. A report comes from a stranger, so it is only
ever read as text. Nothing in it is executed, opened or followed.
"""

import argparse
from collections import Counter
from dataclasses import dataclass, field
from difflib import SequenceMatcher
from itertools import groupby, zip_longest
import json
from pathlib import Path
import re
import sys
import unicodedata


ROOT = Path(__file__).resolve().parents[1]
FORMAT = 2

# NGineHub keeps a report near 1 MB. The rest leaves room for the issue pasted around it.
MAX_FILE = 8 << 20
MAX_LINE = 64 << 10
MAX_LINES = 200_000
MAX_OPS = 5000
MAX_DEVICES = 500
# The app records at most 400 operations. Comparing is quadratic, so it stops there too.
MAX_COMPARED = 400
SHOWN_TEXT = 300
SHOWN_ROWS = 20

SECTIONS = {
    "problem", "findings", "computer", "devices", "programs", "state", "events", "traffic", "crash",
    "recording", "recording-info", "pace",
}
START = re.compile(r"^(?P<quote>[\s>\ufeff]*)NGineHub report (?P<version>\d{1,9})\s*$")
FENCE = re.compile(r"^\s*(`{3,}|~{3,})")
SECTION = re.compile(r"^\[([a-z][a-z-]{0,30})(?: ([^\]]{0,300}))?\]$")
MODEL = r"[0-9A-Fa-f]{4}:[0-9A-Fa-f]{4}"
DEVICE = re.compile(rf"\b({MODEL})(?:#(\d{{1,4}}))?")
DEVICE_LINE = re.compile(rf'^({MODEL})(?:#(\d{{1,4}}))?\s*(?:"(.*)")?\s*(?:\|\s*(.*))?$')
INTERFACE = re.compile(rf"^\s*(if-?\d{{1,4}}) ({MODEL})\b(.*)$")
DESCRIPTOR = re.compile(r"^\s*descriptor((?: [0-9A-Fa-f]{2})*)(?: \?(\d{1,9}))?$")
GROUP = re.compile(r"^group (\d{1,9}), at (\d{1,9}(?:\.\d{1,9})?)$")
# The other lines of a recording. The app explains them in core/runtime/src/usb_record.rs.
ROUTE = re.compile(r"^route ([<>]f?) ([a-z]{1,20} [0-9A-Fa-f]{2})$")
ANSWERS = re.compile(r"^answers (\d{1,9}(?:\.\d{1,9})?)$")
REPEATED = re.compile(r"^repeated (\d{1,9}), lines (\d{1,9})$")
SKIPPED = re.compile(r"^skipped (\d{1,9})$")
STEP = re.compile(r"^step \d{1,9}, at (\d{1,9}(?:\.\d{1,9})?): (.*)$")
# Reports the app only counts, because their time or contents would tell what the author typed.
QUIET = re.compile(r"^quiet(?: ([0-9A-Fa-f]{2}))?(?: \?(\d{1,9}))? :([a-z-]{1,30}) (<\d{1,9}|\d{1,9}\+)$")
CODE = re.compile(r":[a-z][a-z-]{0,29}")
# Why bytes are missing. The codes come from `Reason::code` in core/runtime/src/privacy.rs.
REASONS = {
    "input-report": "keys, buttons, movement or another report outside the vendor's collections",
    "no-matching-request": "a vendor report nobody asked for, for example a key in software mode",
    "no-description": "nothing says what the report means",
    "lock-lights": "Caps Lock and the other locks",
    "live-lights": "colours of a light frame",
    "after-key-press": "sent just after a key press, so it could tell what was typed",
    "function-not-seen": "a command whose meaning the app asked for before the recording",
    "stream": "a long series of the same command, usually light frames",
    "screen-image": "a picture for the screen of the device",
    "serial-number": "a serial number",
    "looks-like-serial": "text that looks like a serial number",
    "unknown-bytes": "bytes our code does not understand",
    "name": "the name of the device or a profile",
    "key-assignment": "what a key or a button does",
    "macro": "a macro",
    "onboard-memory": "device memory that also holds macros and names",
    "other-device": "another device",
    "not-recorded": "the recording has only the beginning",
    "sound": "sound",
    "other-transfer": "not a HID report",
    "unrecognised": "a command NGineHub does not know",
}
# What to ask the author for when the app had to leave commands out of a recording.
ASK_FOR = {
    "function-not-seen": "The manufacturer's app was already running when the recording started, so {share} of its "
                         "commands were left out. Ask for a new recording: close the app completely, also from the "
                         "notification area, start recording and only then open the app.",
    "after-key-press": "The author typed on the device while recording, so {share} of the commands were left out. "
                       "Ask for a new recording without typing on it.",
}
# One conversation on the command line, `046D:C08B` or `recording 046D:C08B if1`.
CONVERSATION = re.compile(rf"(?:(?:traffic|recording) )?{MODEL}", re.I)
EVENT = re.compile(r"^(-?\d{1,9}(?:\.\d{1,9})?) (! )?([^:]{1,60}): (.*?)(?: x(\d{1,9}))?$")
NUMBER = re.compile(r"-?\d{1,9}(?:\.\d{1,9})?")
STAT = re.compile(r"\b([a-z][a-z ]{0,30}?) (\d{1,12}(?:\.\d{1,9})?)(?=,|$)")
ANSI = re.compile(r"(?:\x1b\[|\x9b)[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?|\x1b.?")
# What the author did on a device page. The app writes it down at the end, with the time it took.
TASK = re.compile(r"\b(?:read|save|factory reset|profile \d{1,3}) (?:ok|failed) in (\d{1,9}) ms")


class NotAReport(ValueError):
    pass


def clean(line: str) -> str:
    """Remove everything that could control a terminal or hide text."""
    if line.isascii() and line.isprintable() and len(line) <= MAX_LINE:
        return line.rstrip()
    line = ANSI.sub("", line[:MAX_LINE]).replace("\t", " ")
    return "".join(
        " " if kind in ("Zl", "Zp") else character
        for character in line
        if (kind := unicodedata.category(character)) not in ("Cc", "Cf", "Cs", "Co")
    ).rstrip()


def short(text: str, limit: int = SHOWN_TEXT) -> str:
    return text if len(text) <= limit else text[:limit].rstrip() + f"… ({len(text)} characters)"


def load(path: Path) -> str:
    with path.open("rb") as file:
        data = file.read(MAX_FILE + 1)
    if len(data) > MAX_FILE:
        raise NotAReport(f"the file is larger than {MAX_FILE >> 20} MB")
    # Windows tools often save text as UTF-16.
    wide = data.startswith((b"\xff\xfe", b"\xfe\xff"))
    return data.decode("utf-16" if wide else "utf-8-sig", errors="replace")


@dataclass
class Op:
    """One HID report. The same line is read by `Op::parse` in core/runtime/src/trace/line.rs."""

    age: float
    sign: str
    took: float
    data: bytes = b""
    # Places of the bytes the app removed because they were private. `data` has zeros there.
    masked: frozenset[int] = frozenset()
    length: int = 0
    outcome: str = "done"
    error: str = ""
    repeats: int = 1
    is_hidden: bool = False
    # A code from REASONS. A newer app may use others.
    reason: str = ""
    # Only in recordings: how the report travelled and when the request it answers was sent.
    route: str = ""
    answers: float | None = None

    @property
    def is_request(self) -> bool:
        return self.sign.startswith(">")

    @property
    def has_data(self) -> bool:
        return self.outcome in ("done", "hidden")

    @property
    def is_event(self) -> bool:
        """Written by an older app for a report without a request. A newer one only counts them."""
        return self.sign == "<" and self.is_hidden and len(self.data) < 2 and self.reason in ("", "no-matching-request")

    def payload(self) -> str:
        if self.outcome == "silent":
            return "-"
        parts = ["**" if at in self.masked else f"{byte:02X}" for at, byte in enumerate(self.data)]
        if self.is_hidden:
            parts.append(f"?{self.length}")
        elif self.length > len(self.data) or not parts:
            parts.append(f"+{self.length - len(self.data)}")
        if self.reason:
            parts.append(f":{self.reason}")
        if self.outcome == "failed":
            parts.append(f"! {self.error}")
        return " ".join(parts)

    def different(self, other: "Op") -> list[int]:
        """Places where the bytes differ. Masked bytes are unknown, so they never do."""
        length = max(len(self.data), len(other.data))
        pairs = zip(self.data.ljust(length, b"\0"), other.data.ljust(length, b"\0"))
        hidden = self.masked | other.masked
        return [at for at, (a, b) in enumerate(pairs) if a != b and at not in hidden]

    def as_json(self) -> dict:
        found = {"time": self.age, "sign": self.sign, "took_ms": self.took, "report": self.payload()}
        return found | ({"repeats": self.repeats} if self.repeats > 1 else {})


def number(word: str) -> int:
    if not re.fullmatch(r"\d{1,9}", word):
        raise ValueError(word)
    return int(word)


def parse_op(line: str) -> Op | None:
    words = line.split()
    if len(words) < 3 or words[1] not in (">", ">f", "<", "<f"):
        return None
    if not (NUMBER.fullmatch(words[0]) and NUMBER.fullmatch(words[2])):
        return None
    op = Op(float(words[0]), words[1], float(words[2]))
    data = bytearray()
    masked = set()
    for at, word in enumerate(words[3:], start=3):
        try:
            if word == "-":
                op.outcome = "silent"
            elif word == "!":
                reason = words[at + 1:]
                if reason and re.fullmatch(r"x[0-9]{1,10}", reason[-1]) and int(reason[-1][1:]) <= 0xFFFFFFFF:
                    op.repeats = int(reason.pop()[1:])
                op.outcome, op.error = "failed", " ".join(reason)
                break
            elif word[0] == "?":
                op.outcome, op.length, op.is_hidden = "hidden", number(word[1:]), True
            elif CODE.fullmatch(word):
                op.reason = word[1:]
            elif word[0] == "+":
                op.length = len(data) + number(word[1:])
            elif word[0] == "x":
                op.repeats = number(word[1:])
            elif word == "**":
                masked.add(len(data))
                data.append(0)
                op.length = len(data)
            elif re.fullmatch(r"[0-9A-Fa-f]{2}", word):
                data.append(int(word, 16))
                op.length = len(data)
            else:
                return None
        except ValueError:
            return None
    op.data, op.masked = bytes(data), frozenset(masked)
    return op


@dataclass
class Exchange:
    """A request with everything the program read before the next one."""

    request: Op | None
    replies: list[Op] = field(default_factory=list)

    @property
    def ops(self) -> list[Op]:
        return ([self.request] if self.request else []) + self.replies

    @property
    def problem(self) -> str:
        failed = next((op for op in self.ops if op.outcome == "failed"), None)
        if failed:
            return "failed"
        if any(op.has_data for op in self.replies):
            return ""
        return "no reply" if self.replies else "reply not read"


def quiet(line: str) -> str:
    """`quiet 11 ?20 :no-matching-request <100` in words, or nothing if the line is something else."""
    if not (found := QUIET.match(line)):
        return ""
    count = f"at least {found[4][:-1]}" if found[4].endswith("+") else f"fewer than {found[4][1:]}"
    name = f"report {found[1].upper()}" if found[1] else "without a known number"
    size = f", {found[2]} bytes" if found[2] else ""
    return f"{count}, {name}{size}: {REASONS.get(found[3], found[3])}"


def pair(ops: list[Op]) -> list[Exchange]:
    found: list[Exchange] = []
    for op in ops:
        # Reading a feature report is a question of its own unless it follows a request.
        alone = op.sign == "<f" and not (found and found[-1].request)
        if op.is_request:
            found.append(Exchange(op))
        elif alone or not found:
            found.append(Exchange(None, [op]))
        else:
            found[-1].replies.append(op)
    return found


@dataclass
class Traffic:
    title: str
    model: str
    number: int
    place: str
    program: str
    lines: list[str]
    stats: dict[str, float] = field(default_factory=dict)
    frames: dict[str, float] = field(default_factory=dict)
    ops: list[Op] = field(default_factory=list)
    lights: list[Op] = field(default_factory=list)
    quiet: list[str] = field(default_factory=list)
    unknown: int = 0

    @property
    def is_recorded(self) -> bool:
        """Without the bytes only the failures are left, and those cannot be replayed."""
        return any(op.outcome != "failed" or not op.is_hidden for op in self.ops)

    @property
    def device(self) -> str:
        return f"{self.model}#{self.number}"

    @property
    def name(self) -> str:
        return " ".join(filter(None, (self.device, self.place, self.program)))

    @classmethod
    def parse(cls, title: str, lines: list[str]) -> "Traffic":
        found = DEVICE.search(title)
        model, count = (found[1].upper(), int(found[2] or 1)) if found else ("", 1)
        rest = title.replace(found[0], "", 1).split() if found else title.split()
        place = [word for word in rest if re.fullmatch(rf"if-?\d+|{MODEL}", word)]
        program = [word for word in rest if word not in place]
        traffic = cls(title, model, count, " ".join(place), " ".join(program), lines)
        ops = traffic.ops
        for line in lines:
            if not line:
                continue
            if line.startswith("~"):
                ops = traffic.lights
            elif text := quiet(line):
                traffic.quiet.append(text)
            elif op := parse_op(line):
                if len(ops) < MAX_OPS:
                    ops.append(op)
            elif stats := {name: float(value) for name, value in STAT.findall(line)}:
                (traffic.frames if "frames" in stats else traffic.stats).update(stats)
            else:
                traffic.unknown += 1
        return traffic


@dataclass
class Group:
    """What the manufacturer's app did between two pauses."""

    number: int
    at: float
    ops: list[Op] = field(default_factory=list)
    # Lines to print before the operation with the same number.
    notes: dict[int, list[str]] = field(default_factory=dict)

    def exchanges(self) -> list[Exchange]:
        found: list[Exchange] = []
        asked: list[Exchange] = []
        for op in self.ops:
            if op.is_request:
                found.append(Exchange(op))
                asked.append(found[-1])
            elif op.is_event or not asked:
                # An event of the device, or a question of its own.
                found.append(Exchange(None, [op]))
            elif op.answers is None:
                asked[-1].replies.append(op)
            else:
                # A few requests can have the same time. A reply repeats the beginning of its own.
                same = [exchange for exchange in asked if exchange.request.age == op.answers] or asked[-1:]
                # Without a report number the request starts with an extra zero and the reply does not.
                max(same, key=lambda exchange: max(shared(exchange.request.data[1:], op.data[skip:])
                                                   for skip in (0, 1))).replies.append(op)
        return found


@dataclass
class Recording:
    """The conversation of the manufacturer's app with one interface."""

    title: str
    model: str
    place: str
    lines: list[str]
    described: str = ""
    descriptor: bytes = b""
    groups: list[Group] = field(default_factory=list)
    quiet: list[str] = field(default_factory=list)
    unknown: int = 0

    @property
    def ops(self) -> list[Op]:
        return [op for group in self.groups for op in group.ops]

    @property
    def is_recorded(self) -> bool:
        return bool(self.ops)

    @property
    def name(self) -> str:
        return f"recording {self.title}"

    @classmethod
    def parse(cls, title: str, lines: list[str]) -> "Recording":
        model = found[1].upper() if (found := DEVICE.search(title)) else ""
        place = found[0] if (found := re.search(r"\b(?:if-?\d+|ep[0-9A-Fa-f]{2})\b", title)) else ""
        recording = cls(title, model, place, lines)
        routes: dict[str, str] = {}
        answers, notes, count = None, [], 0
        for line in lines:
            if not line:
                continue
            if found := GROUP.match(line):
                recording.groups.append(Group(int(found[1]), float(found[2])))
            elif found := ROUTE.match(line):
                routes[found[1]] = found[2]
            elif found := ANSWERS.match(line):
                answers = float(found[1])
            elif found := REPEATED.match(line):
                notes.append(f"the next {found[2]} lines came {found[1]} times in a row")
            elif found := SKIPPED.match(line):
                notes.append(f"{found[1]} operations left out by the app")
            elif found := DESCRIPTOR.match(line):
                recording.descriptor = bytes.fromhex(found[1])
            elif text := quiet(line):
                recording.quiet.append(text)
            elif line.startswith("reports: "):
                recording.described = line.removeprefix("reports: ")
            elif op := parse_op(line):
                count += 1
                if count > MAX_OPS:
                    break
                if not recording.groups:
                    recording.groups.append(Group(1, op.age))
                group = recording.groups[-1]
                op.route, op.answers, answers = routes.get(op.sign, ""), answers, None
                if notes:
                    group.notes[len(group.ops)], notes = notes, []
                group.ops.append(op)
            else:
                recording.unknown += 1
        if notes and recording.groups:
            group = recording.groups[-1]
            group.notes[len(group.ops)] = notes
        return recording


def shared(left: bytes, right: bytes) -> int:
    """How many bytes at the beginning are the same."""
    pairs = zip(left, right)
    return next((at for at, (a, b) in enumerate(pairs) if a != b), min(len(left), len(right)))


@dataclass
class Event:
    age: float
    area: str
    text: str
    is_error: bool
    repeats: int = 1

    def line(self) -> str:
        count = f" x{self.repeats}" if self.repeats > 1 else ""
        return f"{'! ' if self.is_error else ''}{self.area}: {short(self.text)}{count}"


@dataclass
class Interface:
    number: str
    usage: str
    release: str = ""
    sizes: dict[str, int] = field(default_factory=dict)
    reports: list[str] = field(default_factory=list)
    text: str = ""
    descriptor: bytes = b""

    @classmethod
    def parse(cls, line: str) -> "Interface | None":
        found = INTERFACE.match(line)
        if not found:
            return None
        details, _, reports = found[3].partition(" reports")
        values = dict(re.findall(r"\b([a-z]{1,20}) ([0-9A-Fa-f]{1,8})\b", details))
        sizes = {name: int(values[name]) for name in ("in", "out", "feature")
                 if values.get(name, "").isdigit()}
        return cls(found[1], found[2].upper(), values.get("release", ""), sizes, reports.split(), line.strip())


USAGES = {
    (0x01, 0x01): "pointer", (0x01, 0x02): "mouse", (0x01, 0x04): "joystick", (0x01, 0x05): "gamepad",
    (0x01, 0x06): "keyboard", (0x01, 0x07): "keypad", (0x01, 0x80): "system keys", (0x0C, 0x01): "media keys",
    (0x59, 0x01): "lamp array",
}


def declared(descriptor: bytes) -> list[str]:
    """The collections of a HID report descriptor with the numbers and lengths of their reports.

    A descriptor that ends too early or makes no sense gives what could be read before that.
    """
    found: list[tuple[int, int, dict[tuple[str, int], int]]] = []
    page = size = count = number = depth = at = 0
    usage: tuple[int, int] | None = None
    saved: list[tuple[int, int, int, int]] = []
    complete = False
    while at < len(descriptor):
        prefix = descriptor[at]
        if prefix == 0xFE:
            at += 3 + (descriptor[at + 1] if at + 1 < len(descriptor) else 0)
            if at > len(descriptor):
                break
            continue
        length = (0, 1, 2, 4)[prefix & 3]
        data = descriptor[at + 1:at + 1 + length]
        if len(data) < length:
            break
        value = int.from_bytes(data, "little")
        at += 1 + length
        item = prefix & 0xFC
        if item in (0x80, 0x90, 0xB0) and depth and found:
            reports = found[-1][2]
            key = ({0x80: "in", 0x90: "out", 0xB0: "feature"}[item], number)
            reports[key] = reports.get(key, 0) + size * count
        elif item == 0xA0:
            if not depth:
                found.append((*(usage or (page, 0)), {}))
            depth += 1
        elif item == 0xC0:
            depth = max(depth - 1, 0)
        elif item == 0x04:
            page = value & 0xFFFF
        elif item == 0x74:
            size = value
        elif item == 0x84:
            number = value & 0xFF
        elif item == 0x94:
            count = value
        elif item == 0xA4:
            saved.append((page, size, count, number))
        elif item == 0xB4 and saved:
            page, size, count, number = saved.pop()
        elif item == 0x08:
            usage = (value >> 16, value & 0xFFFF) if length == 4 else (page, value)
        if item in (0x80, 0x90, 0xA0, 0xB0, 0xC0):
            usage = None
    else:
        complete = not depth
    lines = []
    for page, usage_number, reports in found:
        name = "vendor-defined" if page >= 0xFF00 else USAGES.get((page, usage_number), "standard")
        parts = []
        for sign in ("in", "out", "feature"):
            # The length has the report number in it, like everywhere else in the report.
            sizes = [f"{number:02X} ({(bits + 7) // 8 + 1} bytes)"
                     for (kind, number), bits in sorted(reports.items()) if kind == sign]
            if sizes:
                parts.append(f"{sign} " + " ".join(sizes))
        lines.append(f"{page:04X}:{usage_number:04X} {name}" + (": " + ", ".join(parts) if parts else ""))
    return lines if complete else [*lines, "the descriptor is not complete"]


@dataclass
class Device:
    model: str
    number: int
    name: str
    recognised: str
    interfaces: list[Interface] = field(default_factory=list)

    @property
    def id(self) -> str:
        return f"{self.model}#{self.number}"

    @property
    def integrations(self) -> list[str]:
        """`lifengine` from `lifengine: G502 HERO (mouse)`. Sometimes there are two."""
        return re.findall(r"(?:^|\| )([a-z][a-z0-9_-]*):", self.recognised)


@dataclass
class Crash:
    program: str
    when: str
    cause: str
    place: str
    frames: list[str]


def parse_crash(program: str, lines: list[str]) -> Crash:
    when = cause = place = ""
    frames: list[str] = []
    base = 0
    lines = [line[:1000] for line in lines]
    for at, line in enumerate(lines):
        if found := re.search(r"panicked at (.+?:\d+(?::\d+)?):?\s*(.*)$", line):
            place = place or found[1]
            cause = cause or found[2] or next(filter(None, lines[at + 1:at + 4]), "")
        elif found := re.match(r"^when: (.*)$", line):
            when = when or found[1]
        elif found := re.match(r"^base (0x[0-9a-fA-F]{1,16})$", line):
            base = int(found[1], 16)
        elif found := re.match(r"^\s*at (.*\b(?:core|hub|integrations|sdk)[\\/].*\.rs:\d+(?::\d+)?)$", line):
            frames.append(found[1])
        elif found := re.match(r"^\s*\d+:\s+(0x[0-9a-fA-F]{1,16})\b", line):
            # Without symbols only the distance from the start of the program means something.
            offset = int(found[1], 16) - base
            if base and 0 <= offset < 1 << 30:
                frames.append(f"{program or 'program'}+{offset:#x}")
    if not cause:
        cause = next((line for line in lines if line and not line.startswith("when: ")), "")
    return Crash(program, when, cause, place, frames[:5])


class Report:
    def __init__(self, text: str):
        self.header: dict[str, str] = {}
        self.sections: list[tuple[str, str, list[str]]] = []
        self.notes: list[str] = []
        self._split(text)

        self.problem = self._pairs("problem")
        self.findings = self._lines("findings")
        self.computer = self._lines("computer")
        self.programs = self._lines("programs")
        self.state = self._lines("state")
        self.pace = self._lines("pace")
        self.devices: list[Device] = []
        strange = 0
        for line in self._lines("devices"):
            if interface := Interface.parse(line):
                if self.devices:
                    self.devices[-1].interfaces.append(interface)
            elif found := DESCRIPTOR.match(line):
                if self.devices and self.devices[-1].interfaces:
                    self.devices[-1].interfaces[-1].descriptor = bytes.fromhex(found[1])
            elif len(self.devices) == MAX_DEVICES:
                self.notes.append(f"Only the first {MAX_DEVICES} devices were read.")
                break
            elif found := DEVICE_LINE.match(" ".join(line.split())):
                name, recognised = found[3] or "", found[4] or ""
                self.devices.append(Device(found[1].upper(), int(found[2] or 1), name, recognised))
            else:
                strange += 1
        self.events: list[Event] = []
        for line in self._lines("events"):
            if found := EVENT.match(line):
                self.events.append(Event(float(found[1]), found[3], found[4], bool(found[2]), int(found[5] or 1)))
            else:
                strange += 1
        self.traffic = [Traffic.parse(title, lines) for name, title, lines in self.sections if name == "traffic"]
        self.crashes = [parse_crash(title, lines) for name, title, lines in self.sections if name == "crash"]
        self.recordings = [Recording.parse(title, lines) for name, title, lines in self.sections if name == "recording"]
        self.recorded = self._lines("recording-info")
        strange += sum(talk.unknown for talk in (*self.traffic, *self.recordings))
        if strange:
            self.notes.append(f"Lines not understood: {strange}. This checkout may be older than the app.")

    def _split(self, text: str) -> None:
        # Rust splits lines only at a line feed, so a stray separator must not start a section.
        lines = text.split("\n", MAX_LINES)[:MAX_LINES]
        starts = ((at, found) for at, line in enumerate(lines) if (found := START.match(clean(line[:200]))))
        start, found = next(starts, (0, None))
        if not found:
            hint = " This is the short report of an older version." if "NGineHub diagnostics v1" in text else ""
            raise NotAReport(f"no line 'NGineHub report {FORMAT}' in the file.{hint}")
        self.version = int(found["version"])
        if self.version != FORMAT:
            self.notes.append(f"The report has format {self.version}, this script knows {FORMAT}.")
        quote = found["quote"].replace("\ufeff", "")
        fence = FENCE.match(lines[start - 1].lstrip("> ")) if start else None
        closing = fence[1] if fence else "```"

        current: list[str] | None = None
        for line in lines[start + 1:]:
            if quote:
                line = line[len(quote):] if line.startswith(quote) else line.lstrip("> ")
            line = clean(line)
            if start and line.strip().startswith(closing):
                break
            # A form puts the next answer under its own heading.
            if START.match(line) or (start and not fence and line.startswith("### ")):
                self.notes.append("Text after the report was ignored.")
                break
            section = SECTION.match(line)
            # The text of a crash is free, so only a known name ends it.
            if section and (section[1] in SECTIONS or not self.sections or self.sections[-1][0] != "crash"):
                current = []
                self.sections.append((section[1], section[2] or "", current))
                if section[1] not in SECTIONS:
                    self.notes.append(f"Unknown section [{short(section[1], 40)}] was skipped.")
            elif current is not None:
                current.append(line)
            elif ":" in line:
                name, _, value = line.partition(":")
                self.header.setdefault(name.strip(), value.strip())

    def _lines(self, name: str) -> list[str]:
        return [line for section, _, lines in self.sections if section == name for line in lines if line.strip()]

    def _pairs(self, name: str) -> dict[str, str]:
        found: dict[str, str] = {}
        last = ""
        for line in self._lines(name):
            key, colon, value = line.partition(":")
            if colon and re.fullmatch(r"[a-z][a-z-]{0,30}", key):
                last = key
                found[key] = value.strip()
            elif last:
                found[last] += " " + line.strip()
        return found

    @property
    def app_version(self) -> str:
        return (self.header.get("app", "").split() or [""])[0]

    @property
    def chosen(self) -> str:
        """`046D:C08B#1`, or nothing if the problem is not about a device."""
        found = DEVICE.search(self.problem.get("device", ""))
        return f"{found[1].upper()}#{found[2] or 1}" if found else ""

    def conversations(self, wanted: str) -> list[Traffic]:
        """Sections whose title contains the text, as in `Replay::from_report`."""
        return [traffic for traffic in self.traffic if wanted.upper() in f"TRAFFIC {traffic.title.upper()}"]

    def recordings_of(self, wanted: str) -> list[Recording]:
        return [recording for recording in self.recordings if wanted.upper() in recording.name.upper()]

    def changes(self) -> list[str]:
        """What the author changed, in order. Nobody checked whether it matches the groups."""
        return [line.partition(": ")[2] for line in self.recorded if re.match(r"change \d+: ", line)]

    def left_out(self) -> dict[str, int]:
        """Why packets are missing from the recording. The app gives only `<100` or `1000+`, so this is the least."""
        line = next((line for line in self.recorded if line.startswith("left out: ")), "")
        found = re.findall(r"([a-z-]{1,30}) (?:<(\d{1,9})|(\d{1,9})\+)(?:,|$)", line.partition(": ")[2])
        return {reason: int(below) // 10 if below else int(least) for reason, below, least in found}

    def steps(self) -> list[tuple[float, str]]:
        """What the author did during a live recording and when, on the clock of the recording."""
        found = [STEP.match(line) for line in self.recorded]
        return sorted((float(step[1]), step[2]) for step in found if step)


@dataclass
class Place:
    file: str
    line: int
    code: str
    is_certain: bool

    def __str__(self) -> str:
        return f"{self.file}:{self.line}"


class Source:
    """Looks for USB numbers in our catalogues. Tests are left out, because they use the numbers too."""

    GRANTS = "hub/tests/udev.rs"

    TESTS = re.compile(r"^#\[cfg\(test\)\]\s*mod \w+ \{.*|^#\[test\]\n.*?^\}\n", re.M | re.S)
    NUMBERS = re.compile(r"\b0x([0-9a-f]{4})\b|\bPID_([0-9a-f]{4})", re.I)
    # Only small inclusive ranges in Rust match arms. A filter_map scan
    # (all numbers between two families) does not declare any product.
    PID_RANGE = re.compile(r"\b0x([0-9a-f]{4})\s*\.\.=\s*0x([0-9a-f]{4})\b(?=[^{}\n;]*=>)", re.I)
    CONSTANT = re.compile(r"\bconst (\w+): u16 = 0x([0-9a-fA-F]{4});")
    INTEGRATION = re.compile(r'const INTEGRATION: Integration = Integration \{\s*(?:catalogue(?:\s*:\s*[^,]+)?,\s*)?id:\s*"([\w-]+)",.*?\bname:\s*"([\w-]+)"', re.S)
    TALKS = re.compile(r"\bHidDevice\b|\bimpl(?:<.*>)? \w*Port for\b|\bdyn \w*Port\b")

    def __init__(self, root: Path = ROOT):
        self.root = root
        self.files: dict[str, str] = {}
        self.tables: dict[str, str] = {}
        self.index: dict[int, list[tuple[str, int]]] = {}
        self.constants: dict[tuple[str, str], int] = {}
        self.vendors: dict[str, set[int]] = {}
        self.makes: dict[str, set[int]] = {}
        self.folders: dict[str, str] = {}
        paths = [*root.glob("integrations/**/src/**/*.rs"), *root.glob("core/runtime/src/**/*.rs")]
        for path in sorted(paths):
            if path.stem in ("tests", "fake") or path.parent.name == "tests":
                continue
            file = path.relative_to(root).as_posix()
            text = path.read_text(encoding="utf-8")
            # Blank lines keep the line numbers.
            text = self.TESTS.sub(lambda tests: "\n" * tests[0].count("\n"), text)
            self.files[file] = text
            folder = self.folder(file)
            for pair in self.PID_RANGE.finditer(text):
                first, last = (int(value, 16) for value in pair.groups())
                if last - first <= 255:
                    for pid in range(first + 1, last):
                        self.index.setdefault(pid, []).append((file, pair.start()))
            for found in self.NUMBERS.finditer(text):
                self.index.setdefault(int(found[1] or found[2], 16), []).append((file, found.start()))
            numbers = re.findall(r"\b0x([0-9a-fA-F]{4})\b|\bVID_([0-9a-fA-F]{4})", text)
            self.vendors.setdefault(folder, set()).update(int(a or b, 16) for a, b in numbers)
            for name, value in self.CONSTANT.findall(text):
                self.constants[file, name] = int(value, 16)
                self.constants.setdefault((folder, name), int(value, 16))
                if name in ("VID", "VENDOR", folder.rpartition("/")[2].upper()):
                    self.makes.setdefault(folder, set()).add(int(value, 16))
            if found := self.INTEGRATION.search(text):
                self.folders[found[1].lower()] = self.folders[found[2].lower()] = folder
        for path in sorted(root.glob("integrations/**/data/*.json")):
            self.tables[path.relative_to(root).as_posix()] = path.read_text(encoding="utf-8")
        # This generator also owns explicit hidraw grants. Keep the VID and
        # PID together. Permission to open a device does not identify a driver.
        self.grants: dict[tuple[int, int], Place] = {}
        generator = root / self.GRANTS
        if generator.is_file():
            lines = generator.read_text(encoding="utf-8").splitlines()
            for line, code in enumerate(lines, 1):
                match = re.fullmatch(r"UsbModel::new\(0x([0-9a-fA-F]{4}),\s*0x([0-9a-fA-F]{4})\),?", code.strip())
                if match:
                    pair = (int(match[1], 16), int(match[2], 16))
                    self.grants[pair] = Place(self.GRANTS, line, code.strip(), True)

    @staticmethod
    def folder(file: str) -> str:
        return "/".join(file.split("/")[:2])

    def version(self) -> str:
        try:
            found = re.search(r'^version = "([^"]+)"', (self.root / "Cargo.toml").read_text(encoding="utf-8"), re.M)
        except OSError:
            return ""
        return found[1] if found else ""

    def _value(self, file: str, name: str) -> int | None:
        if name.startswith("0x"):
            return int(name, 16)
        name = name.rsplit("::", 1)[-1]
        return self.constants.get((file, name), self.constants.get((self.folder(file), name)))

    def _maker(self, file: str, name: str, depth: int = 3) -> int | None:
        """The vendor a constructor such as `roccat(0x2cee, …)` fills in."""
        text = self.files[file]
        start = re.search(rf"\bfn {name}\b", text)
        if not start or not depth:
            return None
        body = text[start.end():].split("\n}\n", 1)[0]
        body = body.partition("{")[2]
        # Product filters can precede the constructor and contain other PIDs.
        # Prefer the explicit (vendor, pid) pair to an unrelated literal.
        if pair := re.search(r"\(\s*(0x[0-9a-fA-F]{4}|[A-Z][A-Z0-9_]+)\s*,\s*pid\s*\)", body):
            return self._value(file, pair[1])
        for word in re.findall(r"\b(?:0x[0-9a-fA-F]{4}|[A-Z][A-Z0-9_]+)\b", body):
            if (value := self._value(file, word)) is not None:
                return value
        for call in re.findall(r"\b([a-z_]\w*)\(", body):
            if call != name and (value := self._maker(file, call, depth - 1)) is not None:
                return value
        return None

    def _base(self, file: str, at: int, depth: int = 3) -> int | None:
        """The vendor of `..NAME`, from which a model takes the fields it does not mention."""
        found = re.compile(r"\.\.(?:\w+::)?([A-Z][A-Z0-9_]+)\b").search(self.files[file], at, at + 2000)
        if not found or not depth:
            return None
        start = re.compile(rf"\bconst {found[1]}: (?:Self|Model|\w+) = \w+ \{{")
        for name in sorted(self.files, key=lambda name: (name != file, not name.startswith("core/"))):
            if base := start.search(self.files[name]):
                body = self.files[name][base.end():].partition("}")[0]
                if vendor := re.search(r"\bvid: ([\w:]+)", body):
                    return self._value(name, vendor[1])
                return self._base(name, base.end(), depth - 1)
        return None

    def _vendor(self, file: str, at: int) -> int | None:
        """The vendor number written next to a product number."""
        before = self.files[file][max(0, at - 200):at]
        word = r"(0x[0-9a-fA-F]{4}|[A-Za-z_:]*[A-Z][A-Z0-9_]*)"
        if found := re.search(r"VID_([0-9a-fA-F]{4})&$", before):
            return int(found[1], 16)
        if found := re.search(rf"\(\s*{word}\s*,\s*$", before):
            return self._value(file, found[1])
        if found := re.search(rf"\bvid: {word},\s*pid: $", before):
            return self._value(file, found[1])
        if re.search(r"\bpid: $", before):
            return self._base(file, at)
        if found := re.search(r"\b([a-z_]\w*)\(\s*$", before):
            return self._maker(file, found[1])
        return None

    def find(self, model: str) -> list[Place]:
        """Places that mention the model. A name in quotes comes first, because that is the catalogue."""
        vid, pid = (int(part, 16) for part in model.split(":"))
        found: list[Place] = []
        for file, at in self.index.get(pid, []):
            folder = self.folder(file)
            vendor = self._vendor(file, at)
            if vendor is None and vid in self.makes.get(folder, ()):
                vendor = vid
            if vendor != vid and (vendor is not None or vid not in self.vendors[folder]):
                continue
            text = self.files[file]
            start = text.rfind("\n", 0, at) + 1
            code = text[start:].split("\n", 1)[0].strip()
            found.append(Place(file, text.count("\n", 0, at) + 1, short(code, 100), vendor == vid))
        for file, text in self.tables.items():
            if vid in self.makes.get(self.folder(file), ()) and (row := re.search(rf'\[{pid}, ?"([^"]+)"\]', text)):
                found.append(Place(file, text.count("\n", 0, row.start()) + 1, row[1], True))
        if not found and (grant := self.grants.get((vid, pid))):
            return [grant]
        found.sort(key=lambda place: (
            not place.is_certain, not place.file.startswith("integrations/"), '"' not in place.code))
        return found

    def makers(self, vid: int) -> list[str]:
        """Integrations that mention the vendor."""
        return sorted(folder for folder, known in self.vendors.items()
                      if vid in known and folder.startswith("integrations/"))

    def handlers(self, folder: str, places: list[Place]) -> list[str]:
        """Files that talk to the device, those named after its protocol first."""
        code = " ".join(place.code for place in places if self.folder(place.file) == folder)
        for place in places:
            for call in re.findall(r"\b([a-z_]\w*)\(", place.code):
                if place.file in self.files and (start := re.search(rf"\bfn {call}\b", self.files[place.file])):
                    code += self.files[place.file][start.end():].split("\n}\n", 1)[0]
        words = {squeezed(word) for word in re.findall(r"\w{4,}", code)}
        rows = []
        for file, text in self.files.items():
            shared = file.startswith("core/runtime/src/protocols/")
            if self.folder(file) != folder and not shared:
                continue
            stem = squeezed(Path(file).stem)
            named = stem in words or any(word.startswith(stem) for word in words if len(stem) > 4)
            uses = any(f"protocols::{Path(file).stem}" in other for name, other in self.files.items()
                       if self.folder(name) == folder) if shared else True
            talks = bool(self.TALKS.search(text)) or "/protocol" in file
            if uses and Path(file).stem not in ("lib", "catalog", "main") and (named or talks):
                rows.append((not named, not talks, shared, file))
        best = [row for row in rows if row[:2] == (False, False)]
        return [row[-1] for row in sorted(best or rows)[:5]]


def squeezed(word: str) -> str:
    """`HidPlusPlus` and `hidpp` are the same protocol."""
    return word.lower().replace("_", "").replace("plus", "p")


def started(event: Event) -> float | None:
    """When the author clicked, or nothing if the app did it on its own."""
    # `logingine/device` comes from the journal of an engine.
    area = event.area.rpartition("/")[2]
    if area == "device" and (task := TASK.search(event.text)):
        return round(event.age - int(task[1]) / 1000, 3)
    return event.age if area == "rgb" and event.text.startswith("shared ") else None


def last_action(report: Report) -> tuple[float, Event] | None:
    """The last click before the last error. Without one the last thing that worked is the best guess."""
    clicks = [(at, event) for event in report.events if (at := started(event)) is not None]
    calm = [(event.age, event) for event in report.events if not event.is_error]
    last = max((event.age for event in report.events if event.is_error), default=None)
    before = [action for action in clicks or calm if last is None or action[0] <= last]
    return max(before or clicks or calm, key=lambda action: action[0], default=None)


def errors_of(report: Report) -> list[Event]:
    found = [event for event in report.events if event.is_error]
    for traffic in report.traffic:
        for op in traffic.ops:
            if op.outcome == "failed":
                found.append(Event(op.age, traffic.name, f"{op.sign} {op.payload()}", True, op.repeats))
    return sorted(found, key=lambda event: event.age)


def misfits(report: Report, traffic: Traffic) -> list[str]:
    """Requests that do not fit the interface they were sent to."""
    shapes = [interface for device in report.devices if device.id == traffic.device
              for interface in device.interfaces
              if f"{interface.number} {interface.usage}".lower() == traffic.place.lower()]
    if len(shapes) != 1:
        return []
    shape = shapes[0]
    found = []
    for op in traffic.ops:
        name, letter = {">": ("out", "o"), ">f": ("feature", "f"), "<f": ("feature", "f")}.get(op.sign, ("", ""))
        size = shape.sizes.get(name, 0)
        # Three zeros mean that the system did not give the lengths.
        if name and not size and any(shape.sizes.values()):
            kind = "output" if name == "out" else name
            found.append(f"{traffic.name}: used {op.sign}, but the interface has no {kind} reports")
        elif op.is_request and size and op.length > size:
            found.append(f"{traffic.name}: sent {op.length} bytes with {op.sign}, the interface takes {size}")
        known = {report[1:].upper() for report in shape.reports if report[0] == letter}
        if known and op.data and f"{op.data[0]:02X}" not in known:
            found.append(f"{traffic.name}: report {op.data[0]:02X} with {op.sign} is not on the interface's list")
    return list(dict.fromkeys(found))


def silent_devices(report: Report) -> list[dict]:
    found = []
    for traffic in report.traffic:
        stats = {name: int(traffic.stats.get(name, 0)) for name in ("sent", "received", "silent", "failed")}
        without = [exchange.request.payload() if exchange.request else exchange.replies[0].payload()
                   for exchange in pair(traffic.ops) if exchange.problem in ("no reply", "failed")]
        if stats["silent"] or stats["failed"] or without:
            found.append({"device": traffic.name, **stats, "requests": without[:3]})
    return found


def speeds(report: Report) -> list[dict]:
    found = []
    for traffic in report.traffic:
        frames = traffic.frames
        if frames.get("frames"):
            row = {"device": traffic.name, **frames}
            # A frame that takes longer than the time between frames makes the animation stutter.
            row["stutters"] = bool(frames.get("rate")) and frames.get("slowest", 0) > 1000 / frames["rate"]
            found.append(row)
    return found


def next_steps(report: Report, source: Source, name: str, known: dict[str, list[Place]]) -> list[str]:
    steps = []
    ours, theirs = source.version(), report.app_version
    if ours and theirs and ours != theirs:
        commit = report.header.get("commit", "")
        changes = f": git log --oneline {commit}.." if re.fullmatch(r"[0-9a-f]{7,40}", commit) else "."
        steps.append(f"The report is from {theirs} and this checkout is {ours}. Look at the later changes{changes}")
    ours_in = re.compile(r"(?:core|hub|integrations|sdk)[\\/][\w\\/-]+\.rs:\d+")
    for crash in report.crashes:
        place = ours_in.search(" ".join([crash.place, *crash.frames]))
        place = place[0].replace("\\", "/") if place else ""
        if place and (source.root / place.partition(":")[0]).is_file():
            steps.append(f"The crash points to {place}.")
    for traffic in report.traffic:
        steps += misfits(report, traffic)[:3]
    if any(line.startswith("vendor-app:") and "the same device" in line for line in report.findings):
        steps.append("A vendor program uses the same device. Replies we did not ask for would confirm a conflict.")

    device = next((device for device in report.devices if device.id == report.chosen), None)
    model = report.chosen.partition("#")[0]
    title = report.problem.get("device", "")
    if not title:
        steps.append("The author chose no device. Start with the errors.")
        return steps
    places = known.get(model) or source.find(model) if model else []
    # Parts of the computer have no USB number, so the name of the integration stands first.
    names = device.integrations if device else title.split()[:1]
    folder = next((source.folders[name] for name in names if name in source.folders), "")
    grant_only = len(places) == 1 and places[0].file == source.GRANTS
    if grant_only:
        steps.append(f"{model} has a Linux hidraw permission at {places[0]}. "
                     "Check the live OpenRGB controller list for rgbNgine support.")
    if not folder and places and not grant_only:
        folder = source.folder(places[0].file)
    if places and device and not names and not grant_only:
        steps.append(f"{model} is in our source, but the app did not recognise it. Check the version and the extra "
                     f"conditions near {places[0]}, for example the USB name or the usage page.")
    if folder:
        steps.append(f"Integration: {folder}")
        if places:
            named = [place for place in places if place.file.startswith("integrations/")] or places
            steps.append("Model: " + ", ".join(str(place) for place in named[:3]))
        handlers = source.handlers(folder, places)
        steps.append("Protocol: " + (", ".join(handlers) or "none of our own, see core/runtime/src/openrgb"))
        notes = [f"docs/review-{folder.split('/')[1]}.md"]
        notes += [f"docs/protocols/{Path(handler).stem}.md" for handler in handlers]
        notes = [note for note in notes if (source.root / note).is_file()]
        if notes:
            steps.append("Notes: " + ", ".join(notes))
    elif model and not grant_only:
        vendors = source.makers(int(model[:4], 16))
        where = f"The same vendor number is used in {', '.join(vendors)}." if vendors else (
            "No integration uses its vendor number.")
        steps.append(f"{model} is not in our source. {where}")
        if device and any(interface.usage == "FF60:0061" for interface in device.interfaces):
            steps.append("The device has the QMK and VIA collection FF60:0061. See integrations/via.")
    if not model:
        return steps
    left_out = report.left_out()
    groups = [re.match(r"group \d{1,9}, at .*, requests (\d{1,9})$", line) for line in report.recorded]
    shown = sum(int(group[1]) for group in groups if group)
    for reason, advice in ASK_FOR.items():
        if least := left_out.get(reason):
            # Every command has a reply, and both are counted.
            steps.append(advice.format(share="most" if least // 2 >= shown else "some"))
    talk = report.conversations(model)
    name = f'"{name}"' if " " in name else name
    if any(recording.is_recorded for recording in report.recordings_of(model)):
        steps.append(f"Recording of the manufacturer's app: python scripts/report.py {name} "
                     f'--traffic "recording {model}"')
    if any(traffic.is_recorded for traffic in talk):
        steps.append(f"Conversation: python scripts/report.py {name} --traffic {model}")
        steps.append(f"Recording for a test: python scripts/report.py {name} --fixture {model}")
    elif talk:
        steps.append("The bytes were left out, as in every pasted summary. Look for the saved file in the issue.")
    else:
        steps.append("The app did not talk to this device at all.")
    return steps


def diagnose(report: Report, source: Source, name: str = "FILE") -> dict:
    known = {device.model: source.find(device.model) for device in report.devices}
    if not source.files:
        report.notes.append("The source was not found, so no model could be looked up.")
    action = last_action(report)
    zero = action[0] if action else 0.0
    device = next((device for device in report.devices if device.id == report.chosen), None)
    return {
        "format": report.version,
        "header": report.header,
        "problem": report.problem,
        "findings": report.findings,
        "device": {
            "id": report.chosen,
            "name": device.name if device else "",
            "recognised": device.recognised if device else "",
            "interfaces": [interface.text for interface in device.interfaces] if device else [],
        } if report.chosen else None,
        "reports": declared_by(report),
        "recording": report.recorded,
        "devices": [{
            "id": device.id,
            "name": device.name,
            "recognised": device.recognised,
            "source": [{"file": place.file, "line": place.line, "code": place.code, "certain": place.is_certain}
                       for place in known[device.model][:5]],
        } for device in report.devices],
        "action": {"time": action[0], "event": action[1].line()} if action else None,
        "errors": [{"time": event.age, "after_action": round(event.age - zero, 3), "event": event.line()}
                   for event in errors_of(report)],
        "silent": silent_devices(report),
        "programs": report.programs,
        "state": report.state,
        "computer": report.computer,
        "crashes": [vars(crash) for crash in report.crashes],
        "speed": speeds(report),
        "pace": report.pace,
        "next": next_steps(report, source, name, known),
        "notes": report.notes,
    }


def declared_by(report: Report) -> list[dict]:
    """Descriptors in words. Identical devices are described once."""
    found: list[dict] = []
    for device in report.devices:
        lines = [f"{interface.number} {line}" for interface in device.interfaces if interface.descriptor
                 for line in declared(interface.descriptor)]
        same = next((row for row in found if row["reports"] == lines), None)
        if same:
            same["devices"].append(device.id)
        elif lines:
            found.append({"devices": [device.id], "reports": lines})
    return found


def rows(title: str, lines: list[str], limit: int = SHOWN_ROWS) -> list[str]:
    if not lines:
        return []
    more = [f"  … and {len(lines) - limit} more"] if len(lines) > limit else []
    return ["", title, *(f"  {short(line)}" for line in lines[:limit]), *more]


def show_errors(found: dict) -> list[str]:
    action, errors = found["action"], found["errors"]
    if not errors:
        return ["", "No errors recorded"]
    # What happened right after the action explains more than what happened long before it.
    near = sorted(errors, key=lambda error: (error["after_action"] < 0, abs(error["after_action"])))
    kept = near[:SHOWN_ROWS]
    lines = [(error["time"], 1, f"{error['after_action']:+9.3f}  {error['event']}") for error in kept]
    if action:
        lines.append((action["time"], 0, f"{'action':>9}  {action['event']}"))
    title = "Errors, in seconds from the start of the last action" if action else "Errors, in seconds before the report"
    hidden = len(errors) - len(kept)
    return rows(title + (f" ({hidden} further away)" if hidden else ""), [line for *_, line in sorted(lines)], 99)


def show_diagnosis(found: dict) -> list[str]:
    header, problem, device = found["header"], dict(found["problem"]), found["device"]
    lines = [f"NGineHub {header.get('app', 'of unknown version')}", header.get("system", "unknown system")]
    if "created" in header:
        lines[1] += f", report from {header['created']}"
    if "uptime" in header:
        lines[1] += f", {header['uptime']} s after the start"
    if "commit" in header:
        lines[0] += f", commit {header['commit']}"
    if "shortened" in header:
        lines.append(f"Shortened: {header['shortened']}")
    kind = problem.pop("kind", "not given")
    lines += rows(f"Problem: {kind}", [f"{name}: {short(text)}" for name, text in problem.items()])
    lines += rows("Findings of the app", found["findings"])
    if device:
        name = f' "{device["name"]}"' if device["name"] else ""
        text = f"Device: {device['id']}{name}, {device['recognised'] or 'not on the list of devices'}"
        lines += rows(text, device["interfaces"]) or ["", text]
    for row in found["reports"]:
        lines += rows(f"Reports declared by {', '.join(row['devices'][:5])}", row["reports"])
    lines += rows("Recording of the manufacturer's app", found["recording"])

    table = []
    for other in found["devices"]:
        places = other["source"]
        where = f"{places[0]['file']}:{places[0]['line']}" if places else "not in our source"
        where = where if not places or places[0]["certain"] else f"perhaps {where}"
        table.append(f'{other["id"]} "{short(other["name"], 60)}" | {short(other["recognised"], 80)} | {where}')
    lines += rows("Devices", table)
    lines += show_errors(found)
    lines += rows("Devices that did not reply or failed", [
        f"{row['device']}: " + ", ".join(f"{name} {row[name]}" for name in ("sent", "received", "silent", "failed"))
        + (f". First: {short(row['requests'][0], 80)}" if row["requests"] else "")
        for row in found["silent"]
    ])
    lines += rows("Vendor programs", found["programs"])
    for crash in found["crashes"]:
        lines += rows(f"Crash of {crash['program'] or 'the program'} {crash['when']}".rstrip(),
                      [text for text in (crash["cause"], crash["place"], *crash["frames"]) if text])
    lines += rows("Light frames", [
        f"{row['device']}: {row.get('rate', 0):g} per second, average {row.get('average', 0):g} ms, "
        f"slowest {row.get('slowest', 0):g} ms" + (", longer than the time between frames" if row["stutters"] else "")
        for row in found["speed"]
    ])
    lines += rows("Lights against their schedule, in ms", found["pace"])
    lines += rows("What to check next", found["next"])
    lines += rows("Notes", found["notes"])
    return lines


def show_op(op: Op, gap: float | None, repeats: int, mark: str = "") -> str:
    delay = "" if gap is None else f"{gap:.1f}"
    count = f" x{repeats}" if repeats > 1 else ""
    return f"{op.age:10.3f} {delay:>9} {op.sign:<2} {op.took:7.1f}  {op.payload()}{count}{mark}"


def show_traffic(traffic: Traffic) -> list[str]:
    exchanges = pair(traffic.ops)
    problems = [exchange.problem for exchange in exchanges]
    lines = [f"[{traffic.name}]"]
    lines += [", ".join(f"{name} {value:g}" for name, value in stats.items())
              for stats in (traffic.stats, traffic.frames) if stats]
    lines += [f"Only counted: {text}" for text in traffic.quiet]
    if not exchanges:
        return lines + ["No conversation recorded."]
    failed = sum(problem in ("no reply", "failed") for problem in problems)
    unread = problems.count("reply not read")
    lines += [f"requests {len(exchanges)}, without a reply {failed}, reply not read {unread}", "",
              f"{'seconds':>10} {'gap ms':>9}    {'took ms':>7}"]
    end = None
    for exchange, problem in zip(exchanges, problems):
        # Waiting often means the same short read many times.
        for at, (_, same) in enumerate(groupby(exchange.ops, key=lambda op: (op.sign, op.payload()))):
            same = list(same)
            first, last = same[0], same[-1]
            gap = None if end is None else (first.age - end) * 1000
            mark = f"   <- {problem}" if problem and not at else ""
            lines.append(show_op(first, gap, sum(op.repeats for op in same), mark))
            end = last.age + last.took / 1000
    if traffic.lights:
        lines += ["", "Light frames and reports the device sent on its own",
                  *(show_op(op, None, op.repeats) for op in traffic.lights)]
    return lines


def traffic_json(traffic: Traffic) -> dict:
    return {
        "device": traffic.device, "place": traffic.place, "program": traffic.program,
        "stats": traffic.stats, "frames": traffic.frames, "quiet": traffic.quiet,
        "exchanges": [{
            "request": exchange.request.as_json() if exchange.request else None,
            "replies": [op.as_json() for op in exchange.replies],
            "problem": exchange.problem,
        } for exchange in pair(traffic.ops)],
        "lights": [op.as_json() for op in traffic.lights],
    }


def used(op: Op) -> str:
    """Windows sends every report at full length, so zeros at the end do not count."""
    data = op.data
    while data and not data[-1] and len(data) - 1 not in op.masked:
        data = data[:-1]
    return " ".join("**" if at in op.masked else f"{byte:02X}" for at, byte in enumerate(data))


def requests_of(ops: list[Op]) -> list[Op]:
    """Different requests in the order they first appeared."""
    found: dict[tuple[str, str], Op] = {}
    for op in ops:
        if op.is_request and not op.is_hidden and used(op):
            found.setdefault((op.sign, used(op)), op)
    return list(found.values())[:MAX_COMPARED]


def closest(op: Op, others: list[Op]) -> Op | None:
    """The same command with other values, or nothing if every other request is a different command."""
    best = None
    for other in others:
        if other.sign != op.sign or other.data[:1] != op.data[:1]:
            continue
        places = op.different(other)
        # Most protocols name the command in the first bytes. A short report has less of them.
        if places and places[0] < (3 if max(op.length, other.length) >= 7 else 2):
            continue
        if best is None or (len(places), -places[0] if places else 0) < best[0]:
            best = (len(places), -places[0] if places else 0), other
    return best[1] if best else None


def changed_bytes(old: Op, new: Op) -> str:
    """`byte 5: 03 to 06`, and for two neighbours the number they may hold together."""
    places = old.different(new)
    length = max(len(old.data), len(new.data))
    before, after = old.data.ljust(length, b"\0"), new.data.ljust(length, b"\0")
    parts = [f"byte {at}: {before[at]:02X} to {after[at]:02X}" for at in places[:8]]
    if len(places) > 8:
        parts.append(f"{len(places) - 8} more")
    for at in places:
        # Two changed neighbours are often one number.
        if len(places) <= 3 and at + 1 in places:
            high, low = ([int.from_bytes(side[at:at + 2], order) for side in (before, after)]
                         for order in ("big", "little"))
            parts.append(f"bytes {at} and {at + 1} together: {high[0]} to {high[1]}, "
                         f"or {low[0]} to {low[1]} with the low byte first")
    return ", ".join(parts)


def group_differences(recording: Recording) -> list[dict]:
    """How each request differs from the same command in the nearest earlier group."""
    found = []
    earlier: list[tuple[int, list[Op]]] = []
    left = MAX_COMPARED
    for group in recording.groups:
        requests = requests_of(group.ops)[:left]
        left -= len(requests)
        for op in requests:
            for number, others in reversed(earlier):
                if any((other.sign, used(other)) == (op.sign, used(op)) for other in others):
                    break
                if other := closest(op, others):
                    found.append({"groups": [number, group.number], "sign": op.sign, "before": other.payload(),
                                  "after": op.payload(), "changed": changed_bytes(other, op)})
                    break
            else:
                if earlier:
                    found.append({"groups": [None, group.number], "sign": op.sign, "before": None,
                                  "after": op.payload(), "changed": "a new command"})
        if requests:
            earlier.append((group.number, requests))
    return found


def against_ours(recording: Recording, traffic: list[Traffic]) -> dict | None:
    """What the manufacturer's app sends and what we send to the same interface."""
    def place(name: str) -> str:
        # A device with one interface has no number in the paths of Windows.
        return re.sub(r"^if-\d+", "if0", name.partition(" ")[0])

    same = [talk for talk in traffic if talk.is_recorded and talk.model == recording.model
            and place(talk.place) == place(recording.place)]
    if not same:
        return None
    theirs = requests_of(recording.ops)
    ours = requests_of([op for talk in same for op in (*talk.ops, *talk.lights)])
    known = {(op.sign, used(op)) for op in ours}
    sent = dict.fromkeys((op.sign, used(op)) for op in theirs)
    different, only = [], []
    for op in theirs:
        if (op.sign, used(op)) in known:
            continue
        if other := closest(op, ours):
            different.append({"sign": op.sign, "theirs": op.payload(), "ours": other.payload(),
                              "changed": changed_bytes(other, op)})
        else:
            only.append(f"{op.sign} {op.payload()}")
    return {
        "same": [f"{sign} {data}" for sign, data in sent if (sign, data) in known],
        "different": different,
        "only_theirs": only,
        "only_ours": [f"{op.sign} {op.payload()}" for op in ours
                      if (op.sign, used(op)) not in sent and not closest(op, theirs)],
    }


def show_recording(recording: Recording, traffic: list[Traffic], changes: list[str],
                   steps: list[tuple[float, str]]) -> list[str]:
    lines = [f"[{recording.name}]"]
    if recording.described:
        lines.append(f"Reports: {recording.described}")
    lines += [f"  {line}" for line in declared(recording.descriptor)] if recording.descriptor else []
    lines += [f"Only counted: {text}" for text in recording.quiet]
    if not recording.ops:
        return lines + ["No conversation recorded."]
    left = list(steps)

    def done(until: float) -> list[str]:
        """The author's steps since the last call."""
        found = [f"{at:10.3f} ===== {short(text)}" for at, text in left if at <= until]
        del left[:len(found)]
        return found

    if changes:
        lines.append("The author's changes stand next to the groups in the order they were written. "
                     "Check whether they belong together.")
    end = None
    routes: dict[str, str] = {}
    for group in recording.groups:
        change = f", perhaps: {short(changes[group.number - 1])}" if 0 < group.number <= len(changes) else ""
        lines += ["", *done(group.at), f"Group {group.number}, at {group.at:.3f}{change}"]
        failed = {id(exchange.request) for exchange in group.exchanges() if exchange.problem == "failed"}
        for at, op in enumerate(group.ops):
            lines += done(op.age)
            lines += [f"{'':>10} … {note}" for note in group.notes.get(at, [])]
            mark = "   <- failed" if id(op) in failed else ""
            if op.is_event:
                mark = "   <- event, bytes hidden"
            elif op.answers is not None:
                mark = f"   <- answers {op.answers:.3f}"
            if op.route and routes.get(op.sign) != op.route:
                routes[op.sign] = op.route
                mark += f"   ({op.route})"
            gap = None if end is None else (op.age - end) * 1000
            lines.append(show_op(op, gap, op.repeats, mark))
            end = op.age + op.took / 1000
        lines += [f"{'':>10} … {note}" for note in group.notes.get(len(group.ops), [])]
    lines += done(float("inf"))
    reasons = Counter(op.reason for op in recording.ops if op.reason)
    lines += rows("Why bytes are hidden or marked", [
        f"{code}, {count} times: {REASONS.get(code, 'this checkout does not know the reason')}"
        for code, count in reasons.most_common()
    ])

    found = []
    for row in group_differences(recording):
        before, after = row["groups"]
        found.append(f"group {before} to {after}, {row['changed']}" if before else f"new in group {after}")
        found += [f"  {row['sign']} {row['before']}"] if before else []
        found.append(f"  {row['sign']} {row['after']}")
    lines += rows("Differences between groups, counted from the report number as byte 0", found, 3 * SHOWN_ROWS)
    if ours := against_ours(recording, traffic):
        text = [f"the same requests: {len(ours['same'])}"]
        for row in ours["different"]:
            text += [f"the same command, {row['changed']} in theirs", f"  theirs: {row['sign']} {row['theirs']}",
                     f"  ours:   {row['sign']} {row['ours']}"]
        text += [f"only theirs: {line}" for line in ours["only_theirs"]]
        text += [f"only ours: {line}" for line in ours["only_ours"]]
        lines += rows("What the manufacturer's app sends and what we send", text, 3 * SHOWN_ROWS)
    return lines


def recording_json(recording: Recording, traffic: list[Traffic], changes: list[str],
                   steps: list[tuple[float, str]]) -> dict:
    return {
        "recording": recording.title, "device": recording.model, "place": recording.place,
        "reports": declared(recording.descriptor) if recording.descriptor else [],
        "quiet": recording.quiet,
        "changes": changes,
        "steps": [{"time": at, "text": text} for at, text in steps],
        "groups": [{
            "number": group.number, "time": group.at,
            "exchanges": [{
                "request": exchange.request.as_json() if exchange.request else None,
                "replies": [op.as_json() for op in exchange.replies],
            } for exchange in group.exchanges()],
        } for group in recording.groups],
        "differences": group_differences(recording),
        "against_ours": against_ours(recording, traffic),
    }


def fixture(traffic: Traffic | Recording) -> list[str]:
    """Statistics and the conversation. `Replay::from_report` stops at the light frames anyway."""
    kept = []
    for line in traffic.lines:
        if line.startswith("~"):
            break
        kept.append(line)
    while kept and not kept[-1]:
        kept.pop()
    kind = "recording" if isinstance(traffic, Recording) else "traffic"
    return [f"[{kind} {traffic.title}]", *kept]


def alike(left: str, right: str) -> bool:
    """The same bytes. A masked byte is unknown, so it is like any other."""
    pairs = left.split(), right.split()
    return len(pairs[0]) == len(pairs[1]) and all(a == b or "**" in (a, b) for a, b in zip(*pairs))


def first_difference(ours: list[Exchange], theirs: list[Exchange]) -> dict:
    """The first request sent only once and the first request answered in two ways."""
    ours = [exchange for exchange in ours if exchange.request][-MAX_COMPARED:]
    theirs = [exchange for exchange in theirs if exchange.request][-MAX_COMPARED:]
    keys = [[(exchange.request.sign, exchange.request.payload()) for exchange in side] for side in (ours, theirs)]
    found: dict = {"compared": [len(ours), len(theirs)]}
    blocks = SequenceMatcher(None, *keys, autojunk=False).get_opcodes()
    met = False
    for tag, a, a_end, b, b_end in blocks:
        if tag == "equal":
            met = True
            for left, right in zip(ours[a:a_end], theirs[b:b_end]):
                if "reply" in found:
                    break
                answers = [[op for op in side.replies if op.outcome != "silent"] for side in (left, right)]
                for index, (one, two) in enumerate(zip_longest(*answers), start=1):
                    if (one and two and (one.sign, one.repeats) == (two.sign, two.repeats)
                            and alike(one.payload(), two.payload())):
                        continue
                    reply = {"request": left.request.payload()}
                    for label, op in (("this", one), ("other", two)):
                        if op is None:
                            reply[label] = "no reply"
                            continue
                        prefix = f"{op.sign} " if one and two and one.sign != two.sign else ""
                        times = f" x{op.repeats}" if op.repeats != 1 else ""
                        reply[label] = prefix + op.payload() + times
                    found["reply"] = reply | ({"index": index} if index > 1 else {})
                    break
        # The recordings may start at different moments, so a different beginning means nothing.
        elif met and "request" not in found:
            found["request"] = {
                "this": ours[a].request.payload() if a < a_end else None,
                "other": theirs[b].request.payload() if b < b_end else None,
            }
    found["common"] = met
    return found


def compare(ours: Report, theirs: Report) -> dict:
    def only(left: list, right: list) -> list:
        return [item for item in left if item not in right]

    found: dict = {"header": {
        name: [ours.header.get(name, ""), theirs.header.get(name, "")]
        for name in ("app", "commit", "system") if ours.header.get(name) != theirs.header.get(name)
    }}
    lists = {
        "findings": [ours.findings, theirs.findings],
        "programs": [ours.programs, theirs.programs],
        "computer": [ours.computer, theirs.computer],
        "state": [ours.state, theirs.state],
        "devices": [[f'{device.id} "{device.name}"' for device in side.devices] for side in (ours, theirs)],
    }
    for name, (left, right) in lists.items():
        found[name] = {"this": only(left, right), "other": only(right, left)}

    found["same_devices"] = []
    others = {device.id: device for device in theirs.devices}
    for device in ours.devices:
        other = others.get(device.id)
        if not other:
            continue
        shapes = [[interface.text for interface in side.interfaces] for side in (device, other)]
        row = {
            "id": device.id,
            "recognised": [device.recognised, other.recognised] if device.recognised != other.recognised else None,
            "interfaces": {"this": only(*shapes), "other": only(shapes[1], shapes[0])},
        }
        if row["recognised"] or any(row["interfaces"].values()):
            found["same_devices"].append(row)

    found["traffic"] = []
    recorded = [[traffic for traffic in side.traffic if traffic.is_recorded] for side in (ours, theirs)]
    for traffic in recorded[0]:
        for other in recorded[1]:
            if (traffic.model, traffic.place) == (other.model, other.place):
                found["traffic"].append({"device": f"{traffic.model} {traffic.place}".strip(),
                                         **first_difference(pair(traffic.ops), pair(other.ops))})
                break
    return found


def different_byte(left: str, right: str) -> str:
    pairs = zip(left.split(), right.split())
    at = next((at for at, (a, b) in enumerate(pairs) if a != b and "**" not in (a, b)), None)
    return "" if at is None or "no reply" in (left, right) else f", first at byte {at}"


def show_comparison(found: dict, names: tuple[str, str]) -> list[str]:
    lines = [f"this:  {names[0]}", f"other: {names[1]}"]
    for name, (left, right) in found["header"].items():
        lines += rows(name, [f"this:  {left or '-'}", f"other: {right or '-'}"])
    for name in ("findings", "programs", "computer", "state", "devices"):
        sides = found[name]
        lines += rows(f"Different {name}", [f"{'only this' if side == 'this' else 'only other'}: {text}"
                                            for side in ("this", "other") for text in sides[side]])
    for row in found["same_devices"]:
        changes = [f"recognised as: {row['recognised'][0]} / {row['recognised'][1]}"] if row["recognised"] else []
        changes += [f"only {side}: {text}" for side in ("this", "other") for text in row["interfaces"][side]]
        lines += rows(row["id"], changes)
    for row in found["traffic"]:
        changes = []
        if not row["common"]:
            changes.append("No request in common")
        if reply := row.get("reply"):
            index = f" {reply['index']}" if "index" in reply else ""
            changes += [f"First different reply{index}{different_byte(reply['this'], reply['other'])}, to {reply['request']}",
                        f"  this:  {reply['this']}", f"  other: {reply['other']}"]
        if request := row.get("request"):
            changes += [f"First different request{different_byte(request['this'] or '', request['other'] or '')}",
                        f"  this:  {request['this'] or '(none)'}", f"  other: {request['other'] or '(none)'}"]
        lines += rows(f"Conversation with {row['device']}", changes or ["The same requests and replies"])
    if not found["traffic"]:
        lines += ["", "No device has a conversation in both reports"]
    return lines


def write(lines: list[str], out: Path | None) -> None:
    text = "\n".join(lines) + "\n"
    if out:
        out.write_text(text, encoding="utf-8", newline="\n")
    else:
        sys.stdout.write(text)


def main(arguments: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("file", nargs="?", type=Path, help="a saved report or a GitHub issue that contains one")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--traffic", nargs="?", const="", metavar="VID:PID",
                      help="show the conversation as requests and replies, for one device or all of them. "
                           "A recording of the manufacturer's app is compared with ours. "
                           "'recording 046D:C08B' shows only that")
    mode.add_argument("--fixture", metavar="VID:PID",
                      help="print one conversation as a recording for Replay::from_report. "
                           "More of the section title, such as '046D:C08B#1 if1', picks one of several")
    mode.add_argument("--compare", type=Path, metavar="OTHER", help="show how another report differs")
    parser.add_argument("--json", action="store_true", help="print the result as JSON")
    parser.add_argument("--out", type=Path, help="write to a file as UTF-8 instead of printing")
    args = parser.parse_args(arguments)
    # In `--traffic FILE` the file looks like the device.
    if args.file is None and args.traffic and not CONVERSATION.match(args.traffic):
        args.file, args.traffic = Path(args.traffic), ""
    if args.file is None:
        parser.error("the file with the report is missing")
    if args.fixture is not None and (args.json or not CONVERSATION.match(args.fixture)):
        parser.error("--fixture needs a number such as 046D:C08B and does not work with --json")
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")

    reports = []
    for path in filter(None, (args.file, args.compare)):
        try:
            reports.append(Report(load(path)))
        except NotAReport as error:
            print(f"{clean(str(path))} is not a report: {error}", file=sys.stderr)
            return 2
        except OSError as error:
            print(f"Cannot read {clean(str(path))}: {error.strerror}", file=sys.stderr)
            return 2
    report = reports[0]

    if args.compare:
        found = compare(*reports)
        lines = show_comparison(found, (clean(str(args.file)), clean(str(args.compare))))
    elif args.traffic is not None or args.fixture is not None:
        wanted = args.fixture if args.traffic is None else args.traffic
        matching = [*report.conversations(wanted), *report.recordings_of(wanted)]
        recorded = [traffic for traffic in matching if traffic.is_recorded]
        if not matching or (args.fixture and not recorded):
            known = [*report.traffic, *report.recordings]
            names = ", ".join(traffic.name for traffic in known if traffic.is_recorded) or "none"
            print(f"No conversation with {clean(wanted) or 'any device'}. Recorded devices: {names}", file=sys.stderr)
            if matching:
                print("The bytes were left out, as in every pasted summary. Look for the saved file.", file=sys.stderr)
            return 1
        if args.fixture:
            lines = fixture(recorded[0])
            for other in recorded[1:]:
                print(f"Also recorded, with {len(other.ops)} operations: {other.name}", file=sys.stderr)
            if recorded[0].unknown:
                print("Some lines were not understood and the test would skip them.", file=sys.stderr)
            print("Remove macros and identifiers before you commit this recording.", file=sys.stderr)
        else:
            def show(talk: Traffic | Recording, own, recorded):
                if isinstance(talk, Recording):
                    return recorded(talk, report.traffic, report.changes(), report.steps())
                return own(talk)

            found = [show(talk, traffic_json, recording_json) for talk in matching]
            lines = [line for talk in matching for line in (*show(talk, show_traffic, show_recording), "")][:-1]
    else:
        found = diagnose(report, Source(), clean(str(args.file)))
        lines = show_diagnosis(found)
    if args.json:
        lines = [json.dumps(found, ensure_ascii=False, indent=2)]
    write(lines, args.out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
