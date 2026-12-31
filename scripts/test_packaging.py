"""Packaging invariants that can run without installing or elevating anything."""
from pathlib import Path
import re
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
SETUP = (ROOT / "installer/setup.nsi").read_text(encoding="utf-8")


class Packaging(unittest.TestCase):
    @unittest.skipUnless(sys.platform == "win32", "requires the Windows Cargo dependency cache")
    def test_windows_notices_include_the_embedded_qr_license(self):
        from unittest.mock import patch
        import notices

        # CI has already fetched the locked sources during the workspace tests.
        with patch.dict("os.environ", CARGO_NET_OFFLINE="true"):
            output = notices.generate()
        entry = re.search(r"^qrcodegen 1\.8\.0 \| MIT \| (\[\d+\])$", output, re.M)
        self.assertIsNotNone(entry)
        body = output.split("\n" + entry[1] + "\n", 1)[1].split("\n\n[", 1)[0].strip()
        self.assertIn("Copyright (c) Project Nayuki. (MIT License)", body)
        self.assertIn("Permission is hereby granted", body)
        self.assertTrue(body.endswith("other dealings in the\n  Software."))
        self.assertNotIn("pub struct", body)

    def test_qr_license_fallback_rejects_modified_headers_and_other_versions(self):
        import tempfile
        import notices

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "src").mkdir()
            package = dict(name="qrcodegen", version="1.8.0", license="MIT",
                           manifest_path=str(root / "Cargo.toml"), license_file=None)
            (root / "src/lib.rs").write_text("/* Copyright (c) Project Nayuki. (MIT License) */")
            with self.assertRaisesRegex(ValueError, "Review the embedded"):
                notices.notices(package, "apache", "mit")
            for change in (dict(version="1.8.1"), dict(name="unrelated"), dict(license="ISC")):
                with self.subTest(change=change), self.assertRaisesRegex(ValueError, "Missing license files"):
                    notices.notices(package | change, "apache", "mit")

    def test_presentmon_and_notices_in_both_windows_packages(self):
        from presentmon import FILES

        portable = (ROOT / 'scripts/build-windows.ps1').read_text(encoding="utf-8")
        payload = SETUP.split("!macro Payload Action", 1)[1].split("!macroend", 1)[0]
        self.assertLess(portable.index('presentmon.py'), portable.index('Compress-Archive -LiteralPath'))
        self.assertEqual(set(FILES), {"PresentMon.exe", "PresentMon-LICENSE.txt", "PresentMon-THIRD_PARTY.txt"})
        for name in FILES:
            self.assertEqual(payload.count('!insertmacro ${Action} "' + name + '"'), 1)
            self.assertEqual(len(re.findall(r"(?m)^ +\$payload \+= .*'" + re.escape(name) + "'", portable)), 1)

    def test_presentmon_verifies_download_and_offline_cache_before_publication(self):
        import hashlib
        import tempfile
        from unittest.mock import patch
        import presentmon

        files = {name: presentmon.Artifact(item.url, len(name), hashlib.sha256(name.encode()).hexdigest())
                 for name, item in presentmon.FILES.items()}
        contents = {item: name.encode() for name, item in files.items()}
        with tempfile.TemporaryDirectory() as tmp, patch.object(presentmon, "FILES", files):
            cache, out = Path(tmp) / "cache", Path(tmp) / "bin"
            with patch.object(presentmon, "download", side_effect=contents.__getitem__):
                presentmon.stage(out, cache, offline=False)
            with patch.object(presentmon, "download", side_effect=AssertionError("unexpected network request")):
                presentmon.stage(out, cache, offline=True)
                self.assertEqual({p.name: p.read_bytes() for p in out.iterdir()},
                                 {name: name.encode() for name in files})
                path = cache / presentmon.VERSION / "PresentMon-THIRD_PARTY.txt"
                path.write_bytes(b"X" * path.stat().st_size)
                (out / "PresentMon.exe").write_bytes(b"previous")
                with self.assertRaisesRegex(ValueError, "offline cache"):
                    presentmon.stage(out, cache, offline=True)
            with patch.object(presentmon, "download", return_value=path.read_bytes()):
                with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                    presentmon.stage(out, cache, offline=False)
            self.assertEqual((out / "PresentMon.exe").read_bytes(), b"previous")

    def test_wait_for_clip_workers_before_replacing_or_removing_binaries(self):
        stop = SETUP.split("!macro StopApps LifeCommand", 1)[1].split("!macroend", 1)[0]
        self.assertLess(stop.index('Stop "nginehub.exe" "--quit"'), stop.index("WaitForMoments"))
        for section, operation in [('NGineHub', 'AllFiles Replace'), ('Uninstall', 'Payload RemoveFile')]:
            body = SETUP.split(f'Section "{section}"', 1)[1].split("SectionEnd", 1)[0]
            self.assertLess(body.index('!insertmacro StopApps'), body.index(operation))
            self.assertIn('!insertmacro ReleaseMoments', body.split(operation, 1)[1])
        self.assertIn('!insertmacro ${Action} "momentsngine.exe"', SETUP)
        portable = (ROOT / 'scripts/build-windows.ps1').read_text(encoding="utf-8")
        self.assertIn("'momentsngine.exe'", portable)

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
