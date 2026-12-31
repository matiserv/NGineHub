"""Collect project licenses and third-party notices for the Windows or Linux distribution."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"
LINUX = "x86_64-unknown-linux-gnu"
DF_REVISION = "7b14b895fe7fc42cab72b4a4c1e49c982bd6404b"
DF_MODEL = "models/DeepFilterNet3_ll_onnx.tar.gz"
DF_SHA256 = "5998e58e8ba0e09bb76986ef97b84afa065a571ef282d4a1222f341e3251cf3a"
# qrcodegen 1.8.0 ships the full MIT notice in src/lib.rs. This digest covers
# the reviewed text with LF line endings and the Rust comment markers removed.
QR_NOTICE_SHA256 = "714512be3ef78592732f9bcdeebe4ff968b243bf80944b73e23b0ca35a59da39"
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
    identifiers = re.split(r" OR | AND |\s*/\s*", expression.replace("(", "").replace(")", ""))
    if not set(identifiers) <= REVIEWED:
        raise ValueError(f"Review license of {name} before packaging: {expression!r}")

    files = license_files(package)
    if files:
        return [read(path) for path in files]
    if name in APACHE_FALLBACK and expression in {"MIT OR Apache-2.0", "MIT/Apache-2.0"}:
        return [apache]
    if expression == "MIT" and (name, package["version"]) == ("qrcodegen", "1.8.0"):
        header, end, _ = read(package_dir(package) / "src/lib.rs").partition("*/")
        notice = re.sub(r"^ \* ?", "", header.removeprefix("/*"), flags=re.M).strip()
        if not header.startswith("/*") or not end or hashlib.sha256(notice.encode()).hexdigest() != QR_NOTICE_SHA256:
            raise ValueError("Review the embedded qrcodegen 1.8.0 license in src/lib.rs")
        return [notice]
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


def linux_packages(data: dict) -> list[dict]:
    """Only nginehub is built on Linux. Avoid downloading the Windows workspace."""
    import tomllib

    tree = subprocess.check_output([
        "cargo", "tree", "--locked", "--offline", "--target", LINUX, "-p", "nginehub",
        "--edges", "normal,build", "--no-dedupe", "--prefix", "none", "--format", "{p}|{l}",
    ], cwd=ROOT, text=True)
    workspace = {(p["name"], p["version"]) for p in data["packages"]}
    locked = tomllib.loads(read(ROOT / "Cargo.lock"))["package"]
    crates = {(p["name"], p["version"]): p["checksum"] for p in locked
              if p.get("source") == "registry+https://github.com/rust-lang/crates.io-index"}
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).expanduser()
    registry = home / "registry"
    packages = []
    for row in sorted(set(tree.splitlines())):
        label, expression = row.rsplit("|", 1)
        name, version, *suffix = label.replace(" (proc-macro)", "").split()
        version = version.removeprefix("v")
        key = (name, version)
        if suffix and key in workspace:
            continue
        if suffix or key not in crates:
            raise ValueError(f"Review non-registry dependency: {label}")
        # Cargo's normalized manifests and original notices are in the same archive.
        # Check the locked digest to disambiguate caches and avoid unrelated sources.
        dirname = f"{name}-{version}"
        for archive in sorted((registry / "cache").glob(f"*/{dirname}.crate")):
            manifest = registry / "src" / archive.parent.name / dirname / "Cargo.toml"
            if not manifest.is_file():
                continue
            with archive.open("rb") as source:
                if hashlib.file_digest(source, "sha256").hexdigest() != crates[key]:
                    continue
            p = tomllib.loads(read(manifest))["package"]
            if (p["name"], p["version"], p.get("license")) != (*key, expression):
                raise ValueError(f"Cargo metadata mismatch: {row}")
            packages.append(dict(p, manifest_path=str(manifest), license_file=p.get("license-file"),
                                 authors=p.get("authors", []), repository=p.get("repository")))
            break
        else:
            raise ValueError(f"Missing locked source for {label}. Rebuild with the same CARGO_HOME.")
    return packages


def linux_notices(package: dict, apache: str, mit: str, packages: dict) -> list[str]:
    key = package["name"], package["version"]
    expression = package["license"]
    if key == ("self_cell", "1.3.0") and expression == "Apache-2.0 OR GPL-2.0-only":
        return [read(package_dir(package) / "LICENSE-APACHE")]
    if key == ("option-ext", "0.2.0") and expression == "MPL-2.0":
        return [read(package_dir(package) / "LICENSE.txt")]
    # The smaller archives omit the root MIT license included by their siblings.
    if expression == "MIT" and key in {("zed-xim-ctext", "0.3.0"), ("zed-xim-parser", "0.3.0"),
                                      ("harfrust", "0.5.2")}:
        sibling = ("harfrust", "0.12.0") if key[0] == "harfrust" else ("zed-xim", "0.3.0")
        root = packages[sibling]
        if root["repository"] != package["repository"] or root["license"] != expression:
            raise ValueError(f"Review the upstream license for {key}")
        return [read(package_dir(root) / "LICENSE")]
    # These pinned archives omit the Apache text. For dual licenses choose Apache.
    if key in {("accesskit_unix", "0.22.1"), ("accesskit_atspi_common", "0.19.1"),
               ("basic-udev", "0.1.3"), ("pathfinder_geometry", "0.5.1"),
               ("pathfinder_simd", "0.5.7"), ("spirv", "0.4.0+sdk-1.4.341.0")}:
        if expression in {"MIT OR Apache-2.0", "MIT/Apache-2.0", "Apache-2.0"}:
            return [apache]
    return notices(package, apache, mit)


def generate(linux: bool = False) -> str:
    target = LINUX if linux else TARGET
    data = json.loads(subprocess.check_output([
        "cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target,
        *(["--offline", "--no-deps"] if linux else []),
    ], cwd=ROOT))
    if linux:
        packages = linux_packages(data)
        versions = {(p["name"], p["version"]): p for p in packages}
    else:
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
    sdk = "SDK components" if linux else "Integration, API, OLED, Game RGB, RGB Effect and ChatMix SDKs including ngine-chatmix.exe"
    scope = (f"Cargo packages for nginehub on {target}, including normal and build dependencies."
             if linux else f"Cargo workspace for {target}, including build and development dependencies.")
    sections = [
        f"NGineHub {version} | Project licenses and source code\n"
        f"Hub, shared core and built-in integrations | MPL-2.0 {reference(mpl)}\n"
        f"{sdk} | MIT {reference(sdk_mit)}\n"
        f"Official source code: https://github.com/matiserv/NGineHub/tree/{revision}\n"
        "NGineHub is independent of the hardware manufacturers. Brand and product names "
        "belong to their owners and identify hardware compatibility.\n"
        "See NOTICE.md and docs/licenses.md in the source for project and licensing details.",
        "NGineHub | Third-party notices\n"
        f"{scope}\n"
        "Bracketed numbers refer to the full texts below. Alternative licenses remain alternatives.",
        f"Rust standard library ({compiler})\n"
        f"Copyright The Rust Project Developers | Apache-2.0 OR MIT | {reference(apache)} {reference(mit)}\n"
        "https://thanks.rust-lang.org/",
    ]
    if not linux:
        sections.append(
            "SteelSeries mouse definitions derived from rivalcfg | FLOZz and contributors | WTFPL v2\n"
            "https://github.com/flozz/rivalcfg/blob/master/LICENSE"
        )
    sections.append(
        "Genesis Thor 303 TKL key table from Genesis-Thor-303-TKL-Linux | DanFormerly | MIT "
        f"{reference(read(ROOT / 'integrations/genesis/data/thor303-LICENSE.txt'))}\n"
        "https://github.com/DanFormerly/Genesis-Thor-303-TKL-Linux"
    )
    sections.append(
        "Wooting One and Two LED addresses and PWM data from wooting-rgb-sdk.c | "
        f"Copyright 2018 Wooting Technologies B.V. | MPL-2.0 {reference(mpl)}\n"
        "https://github.com/WootingKb/wooting-rgb-sdk/blob/main/src/wooting-rgb-sdk.c"
    )
    sections.append(
        "Razer product numbers and capabilities from UnSynapsed | UnSynapsed contributors | MIT "
        f"{reference(read(ROOT / 'integrations/razer/data/unsynapsed-LICENSE.txt'))}\n"
        "https://github.com/remesis/UnSynapsed"
    )
    sections.append(
        "Rules for reading USB recordings adapted from PeriHub | lamasniper7654 | MIT "
        f"{reference(read(ROOT / 'core/runtime/src/usb_record/perihub-LICENSE.txt'))}\n"
        "https://github.com/hex-dump/perihub"
    )
    sections.append(font_notices(by_name["embedded-graphics"]))
    if linux:
        if "self_cell" in by_name:
            sections.append("self_cell is used under the Apache-2.0 option.")
        if "option-ext" in by_name:
            sections.append(
                "Unmodified source for option-ext under MPL-2.0\n"
                "https://crates.io/api/v1/crates/option-ext/0.2.0/download"
            )
    else:
        sections.extend([
            "SteelSeries magnetic switch tables from steelmc | milescoviello | MIT "
            f"{reference(read(ROOT / 'integrations/steel/core/data/switches-LICENSE.txt'))}",
        ])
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
        bodies = linux_notices(package, apache, mit, versions) if linux else notices(package, apache, mit)
        refs = " ".join(reference(text) for text in bodies)
        lines = [f"{name} {version} | {package['license']} | {refs}"]
        if linux and name in {"pathfinder_geometry", "pathfinder_simd"}:
            lines.append("Copyright © 2019 The Pathfinder Project Developers.")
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
    parser.add_argument("--linux", action="store_true", help="use the offline Linux hub build cache")
    args = parser.parse_args()
    out = args.out
    contents = generate(args.linux)
    if args.linux and "X.Org bitmap fonts via embedded-graphics" not in contents:
        raise ValueError("OLED font notices missing from the Linux package")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(contents, encoding="utf-8", newline="\n")
    print(f"Generated {out}")
