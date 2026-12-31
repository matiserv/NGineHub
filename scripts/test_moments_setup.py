"""Exercise the actual NSIS guard in a temporary directory, without installing.

Run on Windows after cargo build -p momentsngine with makensis on PATH.
Only copies in this test's private directory can be renamed or removed.
"""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[1]
WORKER = ROOT / "target/debug/momentsngine.exe"

HARNESS = r'''
Unicode true
RequestExecutionLevel user
SilentInstall silent
Name "Clip worker test"
OutFile "guard.exe"
!include LogicLib.nsh
!include "moments.nsh"
LangString MomentsBusy 1033 "Busy"
Section
  StrCpy $INSTDIR "$EXEDIR"
  !insertmacro WaitForMoments 15
  ClearErrors
  ${If} ${FileExists} "$EXEDIR\uninstall.marker"
    Delete "$EXEDIR\momentsngine.exe"
  ${Else}
    Rename "$EXEDIR\momentsngine.exe" "$EXEDIR\moments.old"
    IfErrors failed
    Rename "$EXEDIR\moments.new" "$EXEDIR\momentsngine.exe"
  ${EndIf}
  IfErrors failed
  !insertmacro ReleaseMoments
  SetErrorLevel 0
  Goto done
  failed:
    SetErrorLevel 3
  done:
SectionEnd
'''


@unittest.skipUnless(os.name == "nt" and WORKER.exists() and shutil.which("makensis.exe"),
                     "requires the Windows debug recorder and NSIS")
class MomentsSetup(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=ROOT / "target")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.env = dict(os.environ, LOCALAPPDATA=tmp.name)
        self.installed = self.root / WORKER.name
        self.setup = self.root / 'guard.exe'
        shutil.copyfile(WORKER, self.installed)
        shutil.copyfile(ROOT / "installer/moments.nsh", self.root / 'moments.nsh')
        (self.root / 'moments.new').write_bytes(b"replacement")
        (self.root / 'guard.nsi').write_text(HARNESS, encoding='utf-8')
        subprocess.run(["makensis.exe", "/V2", "/WX", "/INPUTCHARSET", "UTF8", "guard.nsi"],
                       cwd=self.root, env=self.env, check=True, timeout=30)

    def start_worker(self, executable):
        # Wait at the version handshake. No recording consent, window or
        # device is used. Closing stdin follows the same shutdown as Hub exit.
        process = subprocess.Popen([executable, "--record"], cwd=self.root, env=self.env,
                                   stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.addCleanup(process.communicate, timeout=10)
        self.assertIn(b'"Hello"', process.stdout.readline())
        return process

    def operation(self):
        proc = subprocess.Popen([self.setup, "/S"], cwd=self.root, env=self.env)
        self.addCleanup(proc.wait, timeout=10)
        return proc

    def test_update_waits_for_exact_installation_only(self):
        portable = self.root / "portable"
        portable.mkdir()
        shutil.copyfile(WORKER, portable / WORKER.name)
        other = self.start_worker(portable / WORKER.name)
        worker = self.start_worker(self.installed)
        installer = self.operation()
        time.sleep(0.25)
        self.assertIsNone(installer.poll())
        self.assertFalse((self.root / "moments.old").exists())
        worker.communicate(timeout=10)
        self.assertEqual(installer.wait(timeout=10), 0)
        self.assertEqual(self.installed.read_bytes(), b"replacement")
        self.assertTrue((self.root / "moments.old").is_file())
        self.assertIsNone(other.poll())

    def test_busy_uninstall_times_out_without_deleting_or_killing(self):
        (self.root / 'uninstall.marker').touch()
        worker = self.start_worker(self.installed)
        self.assertEqual(self.operation().wait(timeout=10), 2)
        self.assertTrue(self.installed.is_file())
        self.assertIsNone(worker.poll())
        worker.communicate(timeout=10)
        self.assertEqual(self.operation().wait(timeout=10), 0)
        self.assertFalse(self.installed.exists())
