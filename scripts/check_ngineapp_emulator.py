"""Exercise the Android debug client against two isolated Rust test services.

Windows only. Use a disposable, unpaired AVD. Build :app:assembleDebug and
:app:assembleDebugAndroidTest in NgineApp first. No desktop Hub is launched.
"""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time


ROOT = Path(__file__).resolve().parents[1]
PACKAGE = "pl.ngine.app.debug"
PROBE = PACKAGE + ".test/pl.ngine.app.platform.Probe"
PORT = "tcp:47326"


def test_programs():
    cmd = ["cargo", "test", "--locked", "--lib", "-p", "ngine-core", "-p",
           "ngine-ui", "-p", "steelngine-core", "--no-run", "--message-format=json"]
    output = subprocess.check_output(cmd, cwd=ROOT, encoding="utf-8")
    programs = {}
    for line in output.splitlines():
        event = json.loads(line)
        if event.get("executable") and event["profile"]["test"]:
            programs[event["target"]["name"]] = event["executable"]
    return programs


def wait_for(path, service, timeout=15):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if service.poll() is not None:
            raise RuntimeError(f"Rust test exited before {path.name}")
        if path.is_file() and path.stat().st_size:
            return
        time.sleep(0.1)
    raise TimeoutError(path.name)


def exercise(adb, program, workspace, apk):
    test = "mobile::tests::" + ("emulator::android_workspace" if workspace else "android_interop")

    def probe(phase=""):
        options = ["-e", "workspace", phase] if phase else []
        output = adb("shell", "am", "instrument", "-w", *options, PROBE)
        print(output.strip())
        expected = ("INSTRUMENTATION_RESULT: result=PASS " + phase).strip()
        if expected not in output.splitlines() or "INSTRUMENTATION_CODE: -1" not in output:
            raise RuntimeError(f"Probe failed at {phase or 'interop'}")

    with tempfile.TemporaryDirectory(prefix="03-workspace-") as temp:
        folder = Path(temp).resolve()
        env = dict(os.environ, NGINEAPP_INTEROP_DIR=str(folder))
        if workspace:
            env["LOCALAPPDATA"] = str(folder)
        with subprocess.Popen([program, "--ignored", "--exact", test, "--nocapture"],
                              cwd=ROOT, env=env) as service:
            try:
                def invitation(name):
                    qr = folder / name
                    wait_for(qr, service)
                    adb("shell", "run-as pl.ngine.app.debug sh -c 'mkdir -p cache && cat > cache/ng-test-qr.json'",
                        data=qr.read_bytes())

                invitation("qr.json")
                probe("create" if workspace else "")
                if workspace:
                    adb("shell", "am", "force-stop", PACKAGE)
                    (folder / "restart.txt").touch()
                    wait_for(folder / "ready.txt", service)
                    adb("install", "-r", "-t", apk)
                    probe("resume")
                    invitation("reader.json")
                    probe("observe")
                    (folder / "revoke.txt").touch()
                    wait_for(folder / "revoked.txt", service)
                    probe("revoked")
                (folder / "done.txt").touch()
                if service.wait(timeout=15) != 0:
                    raise RuntimeError(f"Rust assertions failed in {test}")
            finally:
                if service.poll() is None:
                    service.terminate()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serial", required=True, help="Disposable emulator, e.g. emulator-5554")
    parser.add_argument("--app", type=Path, default=ROOT.parent / "NgineApp")
    args = parser.parse_args()
    if os.name != "nt" or not re.fullmatch(r"emulator-[0-9]+", args.serial):
        parser.error("Use a Windows host and a disposable Android emulator")
    tool = Path(os.environ["ANDROID_HOME"]) / "platform-tools/adb.exe"

    def adb(*command, data=None):
        result = subprocess.run([tool, "-s", args.serial, *command], input=data, check=True,
                                stdout=subprocess.PIPE, timeout=90)
        return result.stdout.decode("utf-8", errors="replace")

    if adb("shell", "getprop", "ro.kernel.qemu").strip() != "1":
        parser.error("Selected target is not an emulator")
    outputs = args.app / "app/build/outputs/apk"
    apk = outputs / "debug/app-debug.apk"
    tests = outputs / "androidTest/debug/app-debug-androidTest.apk"
    if not apk.is_file() or not tests.is_file():
        parser.error("Build :app:assembleDebug and :app:assembleDebugAndroidTest in NgineApp first")
    programs = test_programs()
    adb("reverse", "--no-rebind", PORT, PORT)
    try:
        for path in (apk, tests):
            adb("install", "-r", "-t", path)
        exercise(adb, programs["ngine_core"], False, apk)
        exercise(adb, programs["ngine_ui"], True, apk)
    finally:
        adb("reverse", "--remove", PORT)


if __name__ == "__main__":
    main()
