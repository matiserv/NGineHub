"""Stage the pinned, unmodified OpenRGB distribution next to the NGineHub binary."""
import argparse
import hashlib
from http.client import IncompleteRead
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
PIN = json.loads((ROOT / "core/runtime/src/openrgb/release.json").read_text(encoding="utf-8"))
BASE = "https://codeberg.org/OpenRGB/OpenRGB"
TAG = "release_" + PIN["version"]


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def checked(path, item):
    return path.is_file() and path.stat().st_size == item["size"] and digest(path) == item["sha256"]


def download(url, stage, size):
    # All four release jobs fetch the same source archive. Retry transient
    # transport failures only, never a failed integrity check.
    for attempt in range(3):
        try:
            with urlopen(url, timeout=120) as response, stage.open("wb") as out:
                if not response.url.startswith("https://"):
                    raise ValueError("Insecure OpenRGB redirect")
                left = size + 1
                while left and (data := response.read(min(left, 1024 * 1024))):
                    out.write(data)
                    left -= len(data)
                if left > 1:
                    raise IncompleteRead(b"", left - 1)
            return
        except (URLError, TimeoutError, ConnectionError, IncompleteRead) as exc:
            if attempt == 2 or (isinstance(exc, HTTPError) and exc.code not in (408, 429, 500, 502, 503, 504)):
                raise
            time.sleep(5 * (attempt + 1))


def fetch(cache, name, offline):
    item = PIN[name]
    file = cache / item["file"]
    if checked(file, item):
        return file
    if offline:
        raise SystemExit(f"Missing or invalid OpenRGB file in offline cache: {file}")
    url = (f"{BASE}/archive/{TAG}.tar.gz" if name == "source"
           else f"{BASE}/releases/download/{TAG}/{item['file']}")
    with tempfile.TemporaryDirectory(dir=cache) as tmp:
        stage = Path(tmp) / "download"
        download(url, stage, item["size"])
        if not checked(stage, item):
            raise ValueError(f"OpenRGB size or SHA-256 mismatch: {url}")
        stage.replace(file)
    return file


def tree_hash(root):
    h = hashlib.sha256()
    for path in sorted(root.rglob("*"), key=lambda p: p.relative_to(root).as_posix().encode()):
        if path.is_symlink() or not (path.is_dir() or path.is_file()):
            raise ValueError(f"Unexpected OpenRGB entry: {path}")
        if path.is_file():
            h.update(f"{digest(path)}  ./{path.relative_to(root).as_posix()}\n".encode())
    return h.hexdigest()


def linux(archive, out):
    # Extract the AppImage at build time. The resulting usr/ tree has its own
    # Qt libraries and qt.conf and runs without FUSE or the AppImage runtime.
    dest = out / "OpenRGB"
    if dest.exists():
        if dest.is_dir() and not dest.is_symlink() and tree_hash(dest) == PIN["linux"]["tree"]:
            return
        raise ValueError(f"Unexpected files in {dest}. Please use a fresh output directory.")
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        app = Path(tmp) / "OpenRGB.AppImage"
        shutil.copyfile(archive, app)
        if not checked(app, PIN["linux"]):
            raise ValueError("OpenRGB AppImage SHA-256 mismatch")
        app.chmod(0o700)
        subprocess.run([app, "--appimage-extract"], cwd=tmp, stdout=subprocess.DEVNULL,
                       check=True, timeout=90)
        usr = Path(tmp) / "squashfs-root/usr"
        if tree_hash(usr) != PIN["linux"]["tree"]:
            raise ValueError("OpenRGB Linux tree SHA-256 mismatch")
        (usr / "bin/OpenRGB").chmod(0o755)
        usr.rename(dest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=("linux", "windows"))
    parser.add_argument("out", type=Path)
    parser.add_argument("--cache", type=Path, default=Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "openrgb-package")
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    args.cache.mkdir(parents=True, exist_ok=True)
    args.out.mkdir(parents=True, exist_ok=True)
    offline = args.offline or os.environ.get("CARGO_NET_OFFLINE") == "true"
    archive = fetch(args.cache, args.platform, offline)
    source = fetch(args.cache, "source", offline)
    if args.platform == "windows":
        shutil.copyfile(archive, args.out / "OpenRGB.zip")
        if not checked(args.out / "OpenRGB.zip", PIN["windows"]):
            raise ValueError("OpenRGB Windows SHA-256 mismatch")
    else:
        linux(archive, args.out)
    shutil.copyfile(source, args.out / "OpenRGB-source.tar.gz")
    with tarfile.open(source, "r:gz") as src:
        license_text = src.extractfile("openrgb/LICENSE").read()
    header = (f"OpenRGB {PIN['version']} ({PIN['commit']})\n"
              f"{BASE}/src/tag/{TAG}\nSource code: OpenRGB-source.tar.gz\n\n")
    (args.out / "OpenRGB-LICENSE.txt").write_bytes(header.encode() + license_text)
    print(f"OpenRGB {PIN['version']} {PIN['commit']} ({args.platform}) verified")


if __name__ == "__main__":
    main()
