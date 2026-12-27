from pathlib import Path
import json
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
# static_labels! looks up Polish literals from the protocol tables.
# Reserve this set for generated keys that have no Rust literal.
GENERATED = set()


def unused_keys():
    literals = set()
    for folder in ("core", "integrations", "hub", "sdk"):
        for path in (ROOT / folder).rglob("*.rs"):
            if "target" not in path.parts:
                source = path.read_text(encoding="utf-8")
                literals.update(re.findall(r'(?="([^"\n]+)")', source))
    for file in (ROOT / "core/runtime/i18n/pl").glob("*.json"):
        for key, label in json.loads(file.read_text(encoding="utf-8")).items():
            if key not in literals and label not in literals and key not in GENERATED:
                yield key


class DictionaryTest(unittest.TestCase):
    def test_used_keys(self):
        self.assertEqual(sorted(unused_keys()), [])
