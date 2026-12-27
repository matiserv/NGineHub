//! Teksty licencji projektu są częścią programu. Pełny wykaz zależności
//! powstaje przy pakowaniu programu i leży obok pliku wykonywalnego.
use super::*;
use std::path::{Path, PathBuf};

const REPOSITORY: &str = "https://github.com/matiserv/NGineHub";
const DISCORD: &str = "https://discord.gg/j3SacK3XWX";
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum License {
    Mpl,
    Mit,
}

impl License {
    fn text(self) -> &'static str {
        match self {
            Self::Mpl => include_str!("../../../../LICENSE"),
            Self::Mit => include_str!("../../../../sdk/LICENSE"),
        }
    }
}

fn notices_beside(executable: &Path) -> Option<PathBuf> {
    let path = executable.with_file_name("THIRD-PARTY-NOTICES.txt");
    path.is_file().then_some(path)
}

impl Settings {
    pub(super) fn about(&self, cx: &mut Context<Self>) -> gpui::Div {
        let project = panel_box().child(
            row()
                .justify_between()
                .gap_3()
                .flex_wrap()
                .child(
                    row()
                        .gap_4()
                        .child(icon(
                            Icon::Brand(ngine_core::badge::Badge::Hub),
                            48.,
                            ACCENT,
                        ))
                        .child(heading("NGineHub", t!("hub.about.version", VERSION))),
                )
                .child(
                    row()
                        .gap_2()
                        .flex_wrap()
                        .child(button_with(
                            "about-discord",
                            Icon::External,
                            "Discord",
                            true,
                            cx,
                            |_, cx| cx.open_url(DISCORD),
                        ))
                        .child(primary(
                            "about-github",
                            Icon::External,
                            t!("hub.about.github"),
                            cx,
                            |_, cx| cx.open_url(REPOSITORY),
                        )),
                ),
        );
        let mut licenses = card(t!("hub.about.licenses"));
        for (license, id, name, scope) in [
            (
                License::Mpl,
                "about-mpl",
                "Mozilla Public License 2.0",
                t!("hub.about.app"),
            ),
            (License::Mit, "about-mit", "MIT", t!("hub.about.sdk")),
        ] {
            let open = self.license == Some(license);
            let action = button_with(
                id,
                if open { Icon::Minus } else { Icon::Text },
                if open {
                    t!("hub.about.hide")
                } else {
                    t!("hub.about.show")
                },
                true,
                cx,
                move |view, _| view.license = (!open).then_some(license),
            );
            licenses = licenses.child(license_row(name, scope, action));
            if open {
                licenses = licenses.child(crate::spatial::scroll(
                    format!("{id}-scroll"),
                    div()
                        .id(("license-text", license as usize))
                        .max_h(px(240.))
                        .p_4()
                        .rounded_lg()
                        .bg(rgb(BACKGROUND))
                        .line_height(px(20.))
                        .child(license.text()),
                ));
            }
            licenses = licenses.child(divider());
        }
        let notices = std::env::current_exe()
            .ok()
            .and_then(|path| notices_beside(&path));
        let action = if let Some(path) = notices {
            button_with(
                "about-notices",
                Icon::External,
                t!("hub.about.file"),
                true,
                cx,
                move |_, cx| cx.open_with_system(&path),
            )
        } else {
            button_with(
                "about-docs",
                Icon::External,
                t!("hub.about.docs"),
                true,
                cx,
                |_, cx| cx.open_url(&format!("{REPOSITORY}/blob/main/docs/licenses.md")),
            )
        };
        panel_page()
            .child(project.child(hint(t!("hub.about.independent"))))
            .child(banner(t!("hub.about.hardware_risk")))
            .child(self.diagnostics_card(cx))
            .child(licenses.child(license_row(
                t!("hub.about.third_party"),
                t!("hub.about.notices"),
                action,
            )))
    }
}

fn license_row(name: &'static str, scope: &'static str, action: gpui::AnyElement) -> gpui::Div {
    row()
        .justify_between()
        .gap_3()
        .child(column().min_w_0().gap_1().child(name).child(hint(scope)))
        .child(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_uses_bundled_licenses_and_notices_next_to_the_program() {
        assert!(
            License::Mpl
                .text()
                .starts_with("Mozilla Public License Version 2.0")
        );
        assert!(License::Mit.text().starts_with("MIT License"));
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("nginehub.exe");
        let text = dir.path().join("THIRD-PARTY-NOTICES.txt");
        assert!(notices_beside(&executable).is_none());
        std::fs::write(&text, "example").unwrap();
        assert_eq!(notices_beside(&executable), Some(text));
    }
}
