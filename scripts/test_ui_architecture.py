"""Regression cases for the UI ownership check, using synthetic Cargo metadata."""

import unittest
from pathlib import Path

from check_ui_architecture import ROOT, check_dependencies, check_source


def violations(package, name, *, kind=None, path=None, rename=None):
    dependency = {
        "name": name, "kind": kind, "target": "cfg(windows)", "optional": True,
        "rename": rename, "path": str(ROOT / path) if path else None,
    }
    metadata = {
        "workspace_root": str(ROOT),
        "packages": [{
            "manifest_path": str(ROOT / package / "Cargo.toml"),
            "dependencies": [dependency],
        }],
    }
    return list(check_dependencies(metadata))


class UiOwnership(unittest.TestCase):
    def test_driver_does_not_draw_clocks_or_own_panel_dialogs(self):
        lcd = Path("integrations/keyboard/src/lcd.rs")
        self.assertTrue(list(check_source(lcd,"fn draw_clock() {}")))
        self.assertTrue(list(check_source(Path("integrations/keyboard/panel/src/lib.rs"),"use api::ShellExecuteW;")))
        self.assertFalse(list(check_source(lcd,"fn encode_frame() {}")))
        self.assertFalse(list(check_source(Path("core/runtime/src/screen/fallback.rs"),"fn draw_clock() {}")))

    def test_renamed_optional_target_and_build_dependencies(self):
        for toolkit in ("gpui", "gpui_platform", "egui", "tauri", "iced"):
            with self.subTest(toolkit=toolkit):
                self.assertTrue(violations("integrations/keyboard", toolkit, rename="visuals"))
                self.assertTrue(violations("hub", toolkit))
                self.assertTrue(violations("launchers", toolkit, kind="build"))
                self.assertFalse(violations("core/ui", toolkit))

    def test_native_tray_is_shared_and_has_no_gui_runtime(self):
        for folder in ("core/ui", "core/platform", "integrations/keyboard", "hub"):
            self.assertTrue(violations(folder, "tray-icon", rename="notification"))
        self.assertFalse(violations("core/tray", "tray-icon"))
        self.assertTrue(violations("core/tray", "gpui"))
        self.assertTrue(violations("core/tray", "ngine-ui", path="core/ui"))
        self.assertTrue(violations("integrations/keyboard", "ngine-tray", rename="custom"))
        worker = Path("integrations/keyboard/src/app.rs")
        self.assertFalse(list(check_source(worker, "use ngine_tray::engine as tray;")))
        self.assertTrue(list(check_source(worker, "use ngine_tray::Tray;")))
        self.assertTrue(list(check_source(Path("core/ui/src/tray.rs"), "use tray_icon::Icon;")))
        self.assertFalse(list(check_source(Path("core/tray/src/lib.rs"), "use tray_icon::Icon;")))

    def test_hub_previews_cannot_bypass_the_shared_library(self):
        self.assertTrue(violations("hub", "gpui", kind="dev"))
        self.assertTrue(violations("integrations/keyboard", "gpui", kind="dev"))
        self.assertTrue(violations("hub", "tray-icon", kind="dev"))
        self.assertTrue(list(check_source(Path("hub/examples/preview.rs"), "use gpui::App;")))
        self.assertTrue(list(check_source(Path("hub/src/main.rs"), "use gpui::App;")))

    def test_core_does_not_depend_on_an_integration(self):
        self.assertTrue(violations("core/ui", "driver", path="integrations/light"))
        self.assertTrue(violations("core/runtime", "driver", path="integrations/light"))
        self.assertFalse(violations("integrations/light", "ngine-ui", path="core/ui"))
        self.assertFalse(violations("core/ui", "ngine-core", path="core/runtime"))

    def test_render_hooks_and_native_ui_are_detected(self):
        path = Path("integrations/keyboard/src/panel.rs")
        for code in ("impl Render for Keyboard {}", "use tray_icon::Icon;", "fn page() -> AnyView {}",
                     "canvas(move |_, _| {})", "row().on_mouse_down(...)", "MessageBoxW(...)",
                     "GetOpenFileNameW(...)", "TaskDialogIndirect(...)", "style | WS_VISIBLE"):
            with self.subTest(code=code):
                self.assertTrue(list(check_source(path, code)))
        self.assertFalse(list(check_source(path, "impl Renderer {}\n// example.on_click()\nMode::Render")))
        self.assertFalse(list(check_source(Path("core/platform/src/windows.rs"), "MessageBoxW(...)")))

    def test_file_choosers_and_confirmation_dialogs_live_in_shared_ui(self):
        adapter = Path("integrations/keyboard/src/panel.rs")
        component = Path("core/ui/src/audio_tools/mic.rs")
        for source in ("use ngine_ui::panel::PathPromptOptions;", "cx.prompt_for_paths(options)",
                       "cx\n    .prompt_for_new_path(root, None)", "App::prompt_for_paths(cx, options)",
                       "window.prompt(level, title, None, &[], cx)"):
            with self.subTest(source=source):
                self.assertTrue(list(check_source(adapter, source)))
                self.assertFalse(list(check_source(component, source)))
        self.assertFalse(list(check_source(adapter, "panel.edit_mic(cx, update);")))

    def test_raw_view_cannot_return_to_the_public_integration_contract(self):
        for file, name in (("host", "Integration"), ("device_panel", "Editor"), ("macro_page", "Source")):
            path = Path(f"core/ui/src/{file}.rs")
            source = f"pub struct {name} {{\n    pub view: Option<fn() -> gpui::AnyView>,\n}}"
            self.assertTrue(list(check_source(path, source)))
            self.assertFalse(list(check_source(path, source.replace("gpui::AnyView", "PanelView"))))

    def test_software_rgb_uses_one_catalogue_and_gallery(self):
        editor = Path("core/ui/src/lighting/gallery.rs")
        for path in (Path("core/ui/src/device_panel/view.rs"), Path("core/ui/src/preferences.rs"),
                     Path("integrations/brand/panel/src/games.rs")):
            for source in ("for section in Effect::GROUPS {}", "let list = Ambient::GROUPS;",
                           "use ngine_ui::lighting::Samples;", "fn effect_card() {}"):
                with self.subTest(path=path, source=source):
                    self.assertTrue(list(check_source(path, source)))
                    self.assertFalse(list(check_source(editor, source)))
            self.assertFalse(list(check_source(path, "catalogue::effect_name(light.profile().mode);")))
            self.assertFalse(list(check_source(path, "let modes = firmware.effects();")))

    def test_screen_providers_supply_only_data(self):
        path = Path("core/ui/src/screens.rs")
        for callback in ("fn(&mut App) -> PanelView", "fn() -> gpui::AnyView",
                         "fn(&mut Context<Self>) -> Content", "fn() -> Entity<Editor>"):
            with self.subTest(callback=callback):
                source = f"pub struct Source {{ pub editor: Option<{callback}> }}"
                self.assertTrue(list(check_source(path, source)))
        data = "pub struct Source { pub legacy: fn(DeviceKind) -> Option<oled::Display> }"
        self.assertFalse(list(check_source(path, data)))

    def test_panel_callbacks_return_library_content(self):
        path = Path("core/ui/src/panel.rs")
        source = "pub trait Controller: WidgetHost {\n fn content(&self) -> Content;\n}"
        self.assertFalse(list(check_source(path, source)))
        for raw in ("gpui::AnyElement", "AnyView", "impl IntoElement", "impl Render"):
            with self.subTest(raw=raw):
                self.assertTrue(list(check_source(path, source.replace("Content", raw))))

    def test_opaque_panel_constructors_remain_internal(self):
        path = Path("core/ui/src/panel.rs")
        for name, raw in (("PanelView", "AnyView"), ("Content", "AnyElement")):
            with self.subTest(name=name):
                field = f"pub struct {name}(pub(crate) {raw});"
                self.assertFalse(list(check_source(path, field)))
                self.assertTrue(list(check_source(path, field.replace("pub(crate)", "pub"))))
                for param in (raw, "impl IntoElement", "Entity<Control>"):
                    wrapper = f"impl {name} {{\n pub(crate) fn new(view: {param}) -> Self {{ todo!() }}\n}}"
                    self.assertFalse(list(check_source(path, wrapper)))
                    self.assertTrue(list(check_source(path, wrapper.replace("pub(crate)", "pub"))))
                self.assertTrue(list(check_source(path, f"impl From<{raw}> for {name} {{}}")))
                self.assertTrue(list(check_source(path, f"impl Into<{name}> for {raw} {{}}")))
                self.assertFalse(list(check_source(path, f"impl From<Message> for {name} {{}}")))
                alias = Path("core/ui/src/helpers.rs")
                conversion = f"impl From<gpui::{raw}> for crate::panel::{name} {{}}"
                self.assertTrue(list(check_source(alias, conversion)))
