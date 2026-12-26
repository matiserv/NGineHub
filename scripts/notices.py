"""Collect project licenses and third-party notices for the Windows distribution."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"
DF_REVISION = "7b14b895fe7fc42cab72b4a4c1e49c982bd6404b"
DF_MODEL = "models/DeepFilterNet3_ll_onnx.tar.gz"
DF_SHA256 = "5998e58e8ba0e09bb76986ef97b84afa065a571ef282d4a1222f341e3251cf3a"
FONT_NAMES = "5x8 6x10 7x13 7x13B 9x15 9x15B 9x18 9x18B 10x20".split()
NOTICE_PREFIXES = (
    "license", "licence", "copying", "copyright", "authors", "notice", "unlicense",
)

# Explicit review on new license identifiers. Cargo also accepts legacy MIT/Apache-2.0.
REVIEWED = {
    "0BSD", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause",
    "BSD-3-Clause", "BSL-1.0", "CC0-1.0", "ISC", "MIT", "MIT-0", "Unicode-3.0",
    "Unlicense", "Zlib",
}

# These archives omit license files. Use the Apache option of their dual licenses.
APACHE_FALLBACK = {
    "accesskit", "accesskit_consumer", "accesskit_windows", "asn1-rs-impl",
    "embedded-graphics-core", "lyon_geom", "lyon_path", "profiling",
    "profiling-procmacros", "rtc-crypto", "rtc-dtls", "rtc-shared", "svg_fmt",
}


def read(path: Path) -> str:
    text = path.read_text(encoding="utf-8-sig").rstrip()
    if not text:
        raise ValueError(f"Empty license file at {path}")
    return text


def package_dir(package: dict) -> Path:
    return Path(package["manifest_path"]).parent


def license_files(package: dict) -> list[Path]:
    directory = package_dir(package)
    paths = {
        path for path in directory.iterdir()
        if path.is_file() and path.name.lower().startswith(NOTICE_PREFIXES)
    }
    if package["license_file"]:
        paths.add(directory / package["license_file"])
    if package["name"] == "regex-syntax":
        paths.add(directory / "src/unicode_tables/LICENSE-UNICODE")
    return sorted(paths, key=lambda p: p.name.lower())


def notices(package: dict, apache: str, mit: str) -> list[str]:
    name = package["name"]
    expression = package["license"] or ""
    identifiers = re.split(r" OR | AND |/", expression.replace("(", "").replace(")", ""))
    if not set(identifiers) <= REVIEWED:
        raise ValueError(f"Review license of {name} before packaging: {expression!r}")

    files = license_files(package)
    if files:
        return [read(path) for path in files]
    if name in APACHE_FALLBACK and expression in {"MIT OR Apache-2.0", "MIT/Apache-2.0"}:
        return [apache]
    if expression == "MIT" and (name, package["version"]) == ("taffy", "0.16.1"):
        # https://github.com/DioxusLabs/taffy/blob/main/LICENSE
        return ["Copyright (c) 2018 Visly Inc.\nCopyright (c) 2026 Taffy Authors\n\n" + mit]
    if expression == "MIT" and (name, package["version"]) == ("seahash", "4.1.0"):
        return ["Copyright (c) " + ", ".join(package["authors"]) + "\n\n" + mit]
    raise ValueError(f"Missing license files for {name} {package['version']}")


def check_model(package: dict, features: list[str]) -> str:
    repo = "https://github.com/Rikorose/DeepFilterNet"
    if package["source"] != f"git+{repo}?rev={DF_REVISION}#{DF_REVISION}":
        raise ValueError("Review the DeepFilterNet model license after changing its revision")
    if {f for f in features if f.startswith("default-model")} != {"default-model-ll"}:
        raise ValueError("Review the list of embedded DeepFilterNet models")

    directory = package_dir(package).parent
    with (directory / DF_MODEL).open("rb") as model:
        if hashlib.file_digest(model, "sha256").hexdigest() != DF_SHA256:
            raise ValueError(f"Unexpected model file: {DF_MODEL}")
    return f"{repo}/blob/{DF_REVISION}/README.md#license"


def font_notices(package: dict) -> str:
    directory = package_dir(package) / "fonts/src"
    lines = ["X.Org bitmap fonts via embedded-graphics", "https://gitlab.freedesktop.org/xorg/font/misc-misc"]
    for name in FONT_NAMES:
        data = (directory / f"{name}.bdf").read_bytes()
        notice = next(line for line in data.splitlines() if line.startswith(b"COPYRIGHT "))
        if b"Public domain" not in notice:
            raise ValueError(f"Review licensing of {name}.bdf")
        lines.append(f"{name}  {notice.decode('utf-8')}")
    return "\n".join(lines)


def generate() -> str:
    data = json.loads(subprocess.check_output([
        "cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET,
    ], cwd=ROOT))
    packages = [p for p in data["packages"] if p["id"] not in data["workspace_members"]]
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    by_name = {p["name"]: p for p in packages}

    # The locked anyhow archive supplies the standard texts without a copyright header.
    templates = package_dir(by_name["anyhow"])
    apache = read(templates / "LICENSE-APACHE")
    mit = read(templates / "LICENSE-MIT")
    if not mit.startswith("Permission is hereby granted") or "Version 2.0, January 2004" not in apache:
        raise ValueError("Review the Apache and MIT templates")

    # Keep one verbatim copy of each text and index all its users.
    texts = {}

    def reference(text: str) -> str:
        return texts.setdefault(text, f"[{len(texts) + 1:03}]")

    compiler = subprocess.check_output(["rustc", "--version"], cwd=ROOT, text=True).strip()
    version = next(p["version"] for p in data["packages"]
                   if p["id"] in data["workspace_members"] and p["name"] == "nginehub")
    commit = os.environ.get("GITHUB_SHA", "")
    revision = commit if re.fullmatch(r"[a-fA-F0-9]{40}", commit) else f"v{version}"
    mpl = read(ROOT / "LICENSE")
    sdk_mit = read(ROOT / "sdk" / "LICENSE")
    sections = [
        f"NGineHub {version} | Project licenses and source code\n"
        f"Hub, shared core and official integrations | MPL-2.0 {reference(mpl)}\n"
        f"Integration SDK and ChatMix SDK including ngine-chatmix.exe | MIT {reference(sdk_mit)}\n"
        f"Official source code: https://github.com/matiserv/NGineHub/tree/{revision}\n"
        "See docs/licenses.md in the source for file-level license details.",
        "NGineHub | Third-party notices\n"
        f"Cargo workspace for {TARGET}, including build and development dependencies.\n"
        "Bracketed numbers refer to the full texts below. Alternative licenses remain alternatives.",
        f"Rust standard library ({compiler})\n"
        f"Copyright The Rust Project Developers | Apache-2.0 OR MIT | {reference(apache)} {reference(mit)}\n"
        "https://thanks.rust-lang.org/",
        "SteelSeries mouse definitions derived from rivalcfg | FLOZz and contributors | WTFPL v2\n"
        "https://github.com/flozz/rivalcfg/blob/master/LICENSE",
        "Genesis Thor 303 TKL key table from Genesis-Thor-303-TKL-Linux | DanFormerly | MIT "
        f"{reference(read(ROOT / 'integrations/genesis/data/thor303-LICENSE.txt'))}\n"
        "https://github.com/DanFormerly/Genesis-Thor-303-TKL-Linux",
        "SteelSeries magnetic switch tables from steelmc | milescoviello | MIT "
        f"{reference(read(ROOT / 'integrations/steel/core/data/switches-LICENSE.txt'))}",
        font_notices(by_name["embedded-graphics"]),
    ]
    deep_filter = by_name["deep_filter"]
    source = check_model(deep_filter, nodes[deep_filter["id"]]["features"])
    sections.append(
        f"DeepFilterNet3 LL model weights | {DF_MODEL}\n"
        f"SHA-256 {DF_SHA256}\n"
        f"Same licenses and notices as deep_filter below (MIT OR Apache-2.0).\n{source}"
    )
    if "libsqlite3-sys" in by_name:
        sections.append("SQLite | Public domain\nhttps://sqlite.org/copyright.html")

    sections.append(f"Cargo packages ({len(packages)})")
    for package in sorted(packages, key=lambda p: (p["name"], p["version"])):
        name, version = package["name"], package["version"]
        refs = " ".join(reference(text) for text in notices(package, apache, mit))
        lines = [f"{name} {version} | {package['license']} | {refs}"]
        if package["authors"]:
            lines.append(", ".join(package["authors"]))
        lines.append(package["repository"] or f"https://crates.io/crates/{name}/{version}")
        sections.append("\n".join(lines))

    sections.append("License texts and notices")
    sections.extend(f"{label}\n{body}" for body, label in texts.items())
    return "\n\n".join(sections) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path)
    out = parser.parse_args().out
    contents = generate()
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(contents, encoding="utf-8", newline="\n")
    print(f"Generated {out}")
