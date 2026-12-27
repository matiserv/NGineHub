"""Reject mixed builds, including old binaries without the audio pins."""
import hashlib
import mmap
from pathlib import Path
import sys


def verify(directory: Path):
    effect = directory / "steelngine_effect.dll"
    engine = directory / "audiongine-engine.exe"

    def pin(path):
        with path.open("rb") as source:
            return hashlib.file_digest(source, "sha256").hexdigest().upper().encode("ascii")

    dll_hash, engine_hash = pin(effect), pin(engine)
    # audiongine.exe is only a launcher. All panels run inside nginehub.exe.
    for path in (engine, directory / "nginehub.exe"):
        with path.open("rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as data:
            if data.find(dll_hash) < 0 or (path != engine and data.find(engine_hash) < 0):
                raise ValueError(f"{path.name} does not match the audio package")


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
