"""Packaging invariants that can run without installing or elevating anything."""
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
SETUP = (ROOT / "installer/setup.nsi").read_text(encoding="utf-8")


class Packaging(unittest.TestCase):
    def test_check_audio_before_irreversible_removal(self):
        uninstall = SETUP.split('Section "Uninstall"', 1)[1]
        decision = uninstall.index("Call un.CheckAudioRecovery")
        self.assertIn('!insertmacro StopApps "--zakoncz"', uninstall[:decision])
        for operation in ('"--odinstaluj"', "--remove-bundled-lighting", "Delete ", "RemoveAutostart"):
            self.assertGreater(uninstall.index(operation), decision)

    def test_journal_precedes_replacement_and_is_recovered_before_reuse(self):
        install = SETUP.split('Section "NGineHub"', 1)[1]
        actions = ["Call RecoverStage", "AllFiles RequireFreeName", "AllFiles RecordOriginal",
                   r'Rename "$Stage\pending.ini" "$Stage\active.ini"', "AllFiles Replace"]
        order = [install.index(step) for step in actions]
        self.assertEqual(order, sorted(order))
        restore = SETUP.split("Function RecoverStage", 1)[1].split("FunctionEnd", 1)[0]
        self.assertLess(restore.index("AllFiles Restore"), restore.index("Call CleanStage"))

    def test_release_notes_match_package_and_are_read_by_commit(self):
        version = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)[1]
        notes = ROOT / f"docs/releases/v{version}.md"
        self.assertEqual(notes.read_text(encoding="utf-8").splitlines()[0], f"# NGineHub v{version}")
        workflow = (ROOT / ".github/workflows/windows.yml").read_text(encoding="utf-8")
        self.assertIn("docs/releases/$tag.md?ref=$env:GITHUB_SHA", workflow)
        self.assertIn('--notes-file $file', workflow)

    def test_audio_pins_cover_prebuilt_packages(self):
        import hashlib
        import tempfile
        from check_audio_pins import verify

        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            data = b"effect"
            dll = directory / "steelngine_effect.dll"
            dll.write_bytes(data)
            effect_hash = hashlib.sha256(data).hexdigest().upper().encode()
            helper = b"helper" + effect_hash
            (directory / "audiongine-engine.exe").write_bytes(helper)
            (directory / "audiongine.exe").write_bytes(b"launcher")
            (directory / "nginehub.exe").write_bytes(effect_hash + hashlib.sha256(helper).hexdigest().upper().encode())
            verify(directory)
            dll.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                verify(directory)
            dll.write_bytes(data)
            (directory / "audiongine-engine.exe").write_bytes(helper + b"changed")
            with self.assertRaises(ValueError):
                verify(directory)
