//! Run the language reload in its own process with private preferences. Other
//! tests must never see another locale or write to the user's settings.
use ngine_core::{
    i18n,
    oled::{KEYBOARD, STATION, templates},
};

#[test]
fn existing_oled_pages_follow_language_changes_without_a_restart() {
    const CHILD: &str = "NGINEHUB_OLED_LANGUAGE_TEST_DIR";
    let Some(base) = std::env::var_os(CHILD) else {
        let temp = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .env(CHILD, temp.path())
            .env("LOCALAPPDATA", temp.path())
            .env("XDG_DATA_HOME", temp.path())
            .arg("--exact")
            .arg("existing_oled_pages_follow_language_changes_without_a_restart")
            .status()
            .unwrap();
        assert!(result.success());
        return;
    };
    let folder = ngine_platform::data_dir().unwrap();
    assert_eq!(folder.parent(), Some(std::path::Path::new(&base)));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("language.txt");
    let pages = [STATION, KEYBOARD].map(|size| {
        templates(size)
            .into_iter()
            .find(|p| p.name == "ChatMix")
            .unwrap()
    });
    for (code, game, chat) in [
        ("pl", "Gra", "Czat"),
        ("en", "Game", "Chat"),
        ("de", "Spiel", "Chat"),
        ("fr", "Jeu", "Chat"),
        ("", "Jeu", "Chat"),
    ] {
        std::fs::write(&file, code).unwrap();
        i18n::refresh_language();
        for page in &pages {
            assert_eq!(page.items[0].kind.caption(), Some(game));
            assert_eq!(page.items[3].kind.caption(), Some(chat));
        }
    }
}
