"""Stage Intel's standalone PresentMon x64 console and its notices without running it."""
import argparse
import hashlib
from http.client import IncompleteRead
import os
from pathlib import Path
import tempfile
import time
from typing import NamedTuple
from urllib.error import HTTPError, URLError
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
VERSION = "2.6.1"
RELEASE = f"https://github.com/GameTechDev/PresentMon/releases/download/v{VERSION}"
SOURCE = f"https://raw.githubusercontent.com/GameTechDev/PresentMon/v{VERSION}"


class Artifact(NamedTuple):
    url: str
    size: int
    sha256: str


# The binary digest is published in GitHub's release metadata. Keep both
# upstream notices byte-for-byte from the same tag as the standalone console.
FILES = {
    "PresentMon.exe": Artifact(
        f"{RELEASE}/PresentMon-{VERSION}-x64.exe", 980320,
        "809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a"),
    "PresentMon-LICENSE.txt": Artifact(
        f"{SOURCE}/LICENSE.txt", 1067,
        "4c949341b1893c8c6ad82f7fb4eedf622cd1fd9c22a9af8f19b2dac19d1947b6"),
    "PresentMon-THIRD_PARTY.txt": Artifact(
        f"{SOURCE}/THIRD_PARTY.txt", 6471,
        "e039937f1a2fc2eb8f24a25b4229551a5a8056026d2da878507e20269eb56267"),
}


def valid(data, item):
    return len(data) == item.size and hashlib.sha256(data).hexdigest() == item.sha256


def download(item):
    for attempt in range(3):
        try:
            with urlopen(item.url, timeout=60) as response:
                if not response.url.startswith("https://"):
                    raise ValueError(f"Insecure redirect for {item.url}")
                return response.read(item.size + 1)
        except (URLError, TimeoutError, ConnectionError, IncompleteRead) as exc:
            if attempt == 2 or (isinstance(exc, HTTPError) and exc.code not in (408, 429, 500, 502, 503, 504)):
                raise
            time.sleep(2 * (attempt + 1))


def publish(path, data):
    # Replace the directory entry, never truncate a running binary or follow
    # a stale output link. All three inputs have been verified before staging.
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        staged = Path(tmp) / path.name
        staged.write_bytes(data)
        staged.replace(path)


def stage(out, cache, offline):
    cache = cache / VERSION
    cache.mkdir(parents=True, exist_ok=True)
    verified = {}
    for name, item in FILES.items():
        path = cache / name
        data = path.read_bytes() if path.is_file() and path.stat().st_size == item.size else b""
        if not valid(data, item):
            if offline:
                raise ValueError(f"Missing or invalid PresentMon file in offline cache: {path}")
            data = download(item)
            if not valid(data, item):
                raise ValueError(f"PresentMon size or SHA-256 mismatch: {item.url}")
            publish(path, data)
        verified[name] = data
    out.mkdir(parents=True, exist_ok=True)
    for name, data in verified.items():
        publish(out / name, data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    parser.add_argument("--cache", type=Path, default=target / "presentmon-package")
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    stage(args.out, args.cache, args.offline or os.environ.get("CARGO_NET_OFFLINE") == "true")
    print(f"PresentMon {VERSION} (Windows x64) and notices verified")


if __name__ == "__main__":
    main()
