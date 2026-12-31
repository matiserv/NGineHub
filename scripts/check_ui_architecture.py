"""Guard the host/driver boundary for every Cargo target, without building hardware code."""

import json
from pathlib import Path
import re
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
# Use the actual package name Cargo resolves, including renamed dependencies.
TOOLKITS = {
    "gpui", "egui", "eframe", "iced", "slint", "tauri", "wry",
    "gtk", "gtk4", "dioxus", "fltk", "native-windows-gui", "web-view",
    "winit", "druid", "muda", "ksni", "webview2-com", "skia-safe", "wgpu",
}
UI_SOURCE = re.compile(
    r"\bgpui(?:_platform)?\s*::"
    r"|\b(?:AnyView|AnyElement|IntoElement|PathPromptOptions|PromptLevel)\b"
    r"|\bprompt_for_(?:paths|new_path)\b|\.\s*prompt\s*\("
    r"|\bimpl\s+(?:\w+::)*Render(?:Once)?\s+for\b"
    r"|\bcanvas\s*\("
    r"|\.\s*on_(?:click|mouse_\w+|key_\w+|drag|drop)\s*\("
)
TRAY_SOURCE = re.compile(
    r"\b(?:tray_icon|TrayIconBuilder|TrayIconEvent|Shell_NotifyIcon[WA]|CreatePopupMenu|TrackPopupMenu(?:Ex)?)\b"
)
RAW_TRAY = re.compile(r"\bngine_tray\b(?!\s*::\s*engine\b)")
RAW_VIEW = re.compile(r"\b(?:AnyView|AnyElement|IntoElement|Render|RenderOnce)\b")
CONTRACTS = {
    "host.rs": "Integration",
    "device_panel.rs": "Editor",
    "macro_page.rs": "Source",
    "screens.rs": "Source",
    "panel.rs": "Controller",
}
SCREEN_GUI = re.compile(r"\b(?:App|Context|Entity|Window|PanelView|Content)\b")
PANEL_TYPE = r"(?:PanelView|Content)"
PANEL_PATH = rf"(?:(?:crate::)?panel::)?{PANEL_TYPE}"
RAW_PANEL_INPUT = re.compile(r"\b(?:AnyView|AnyElement|IntoElement|Render|RenderOnce|Entity)\b")
DIALOG = re.compile(
    r"\b(?:MessageBox(?:Ex)?[AW]|TaskDialog(?:Indirect)?|(?:DialogBox|CreateDialog)(?:Param)?[WA]|"
    r"Get(?:Open|Save)FileName[WA]|IFile(?:Open|Save)Dialog|WS_VISIBLE)\b"
)


def inside(path, folder):
    return path == folder or folder in path.parents


def check_dependencies(metadata):
    root = Path(metadata["workspace_root"])
    core = root / "core"
    ui = core / "ui"
    for package in metadata["packages"]:
        manifest = Path(package["manifest_path"])
        folder = manifest.parent
        label = manifest.relative_to(root).as_posix()
        for dep in package["dependencies"]:
            name = dep["name"].replace("_", "-")
            target = Path(dep["path"]) if dep.get("path") else None
            if inside(folder, core) and target and not inside(target, core):
                yield f"{label}: core must not depend on {name} outside core"
            if inside(folder, core) and not inside(folder, ui) and target and inside(target, ui):
                yield f"{label}: shared runtime components cannot pull in the GUI host"
            if name == "tray-icon" and folder != core / "tray":
                yield f"{label}: the native tray backend belongs in core/tray"
            if name == "ngine-tray" and not inside(folder, core) and dep.get("rename"):
                yield f"{label}: use the typed ngine_tray::engine API without aliasing the package"
            if not inside(folder, ui) and (
                name in TOOLKITS or name.startswith(("gpui-", "egui-", "iced-", "tauri-"))
            ):
                yield f"{label}: {name} belongs in core/ui"


def check_contracts(path, text):
    """Public driver entry points must not accept a vendor-supplied renderer."""
    name = CONTRACTS.get(path.name)
    if not name and not re.search(r"\b(?:PanelView|Content)\b", text):
        return
    code = re.sub(r"//[^\n]*", "", text)
    # Conversion traits can be implemented anywhere in the UI crate.
    for conversion in re.finditer(rf"\b(?:Try)?From\s*<([^{{]+)>\s+for\s+{PANEL_PATH}\b"
                                  rf"|\b(?:Try)?Into\s*<\s*{PANEL_PATH}\s*>\s+for\s+([^{{]+)", code):
        if RAW_PANEL_INPUT.search(conversion[1] or conversion[2]):
            yield f"{path}: opaque panels cannot expose public raw view conversions"
    if not name:
        return
    for contract in re.finditer(rf"\bpub\s+(?:struct|trait)\s+{name}\b[^{{]*\{{([^}}]*)\}}", code):
        body = contract[1]
        if RAW_VIEW.search(body):
            yield f"{path}: {name} exposes a raw view instead of a typed panel"
        if path.name == "screens.rs" and SCREEN_GUI.search(body):
            yield f"{path}: screen sources supply data to the shared editor"
    if path.name != "panel.rs":
        return
    # The host can wrap an arbitrary element internally. A public field,
    # conversion or generic renderer constructor would also let drivers do so.
    for wrapper in re.finditer(rf"\bpub\s+struct\s+({PANEL_TYPE})\b([^;}}]*)[;}}]", code):
        if re.search(r"\bpub\s+\w", wrapper[2]):
            yield f"{path}: {wrapper[1]} must keep its fields private to the host"
    for implementation in re.finditer(rf"\bimpl\s+({PANEL_TYPE})\s*\{{(.*?)(?:^\}}|(?=\nimpl\b)|\Z)", code, re.M | re.S):
        for signature in re.finditer(r"\bpub\s+fn\s+([^{]+)\{", implementation[2]):
            if RAW_PANEL_INPUT.search(signature[1]):
                yield f"{path}: {implementation[1]} cannot expose a raw view constructor"


def check_source(path, text):
    # Secondary checks catch re-exports and native APIs in otherwise legitimate
    # dependencies. Point to the first offending line for each source file.
    # Firmware effect lists are distinct. Only the software RGB editor can
    # enumerate the application's catalogue or own effect thumbnails.
    if path.parts[:2] != ("core", "runtime") and path.parts[:4] != ("core", "ui", "src", "lighting"):
        for line, source in enumerate(text.splitlines(), 1):
            code = source.split("//", 1)[0]
            if re.search(r"\b(?:Effect|Ambient)\s*::\s*GROUPS\b|\bImpact\s*::\s*ALL\b"
                         r"|\blighting\s*::\s*Samples\b|\bfn\s+effect_card\b", code):
                yield f"{path}:{line}: use desk::catalogue and the RGB editor in core/ui/src/lighting"
                break
    if path.parts[:2] != ("core", "tray"):
        for line, source in enumerate(text.splitlines(), 1):
            source = source.split("//", 1)[0]
            if TRAY_SOURCE.search(source):
                yield f"{path}:{line}: use the shared native tray in core/tray"
                break
            if path.parts[0] != "core" and RAW_TRAY.search(source):
                yield f"{path}:{line}: workers must use ngine_tray::engine"
                break
    if path.parts[:2] == ("core", "ui"):
        yield from check_contracts(path, text)
        return
    for line, source in enumerate(text.splitlines(), 1):
        source = source.split("//", 1)[0]
        if path.parts[0] == "integrations":
            if "panel" in path.parts and re.search(r"\bShellExecute(?:Ex)?[AW]\b", source):
                yield f"{path}:{line}: use the shared shell in core/platform"
                break
            if re.search(r"\bfn\s+(?:draw_(?:clock|digits?|glyphs?)|render_(?:clock|digits?)|paint_clock)\b", source):
                yield f"{path}:{line}: display drawing belongs to ScreenNGine"
                break
        if UI_SOURCE.search(source):
            yield f"{path}:{line}: move the view or event handler to core/ui"
            break
        if path.parts[:2] != ("core", "platform") and DIALOG.search(source):
            yield f"{path}:{line}: use the shared native dialog in core/platform"
            break


def main():
    result = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked", "--offline"],
        cwd=ROOT, check=True, stdout=subprocess.PIPE,
    )
    metadata = json.loads(result.stdout)
    errors = list(check_dependencies(metadata))
    for directory in ("core", "hub", "integrations", "launchers"):
        for path in sorted((ROOT / directory).rglob("*.rs")):
            errors.extend(check_source(path.relative_to(ROOT), path.read_text(encoding="utf-8-sig")))
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print(f"UI boundary verified for {len(metadata['packages'])} workspace packages.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
