//! The same lock file is consumed by the two release builders.
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize)]
pub(super) struct Pin {
    pub version: &'static str,
    pub commit: &'static str,
    #[cfg(windows)]
    #[serde(rename = "windows")]
    pub platform: Package,
    #[cfg(target_os = "linux")]
    #[serde(rename = "linux")]
    pub platform: Package,
}

#[derive(Deserialize)]
pub(super) struct Package {
    pub file: &'static str,
    #[cfg(windows)]
    pub size: u64,
    #[cfg(windows)]
    pub sha256: &'static str,
    pub tree: &'static str,
}

pub(super) static PIN: LazyLock<Pin> = LazyLock::new(|| {
    let pin: Pin =
        serde_json::from_str(include_str!("release.json")).expect("OpenRGB release lock");
    assert!(
        pin.platform
            .file
            .starts_with(&format!("OpenRGB_{}_", pin.version))
    );
    assert!(pin.platform.file.contains(&format!("_{}.", pin.commit)));
    pin
});

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detector_catalogue_and_sdk_commands_are_qualified_for_one_build() {
        assert_eq!((PIN.version, PIN.commit), ("1.1", "8e16de2"));
        let lock: serde_json::Value = serde_json::from_str(include_str!("release.json")).unwrap();
        for os in ["linux", "windows"] {
            let item = &lock[os];
            assert!(item["file"].as_str().unwrap().starts_with("OpenRGB_1.1_"));
            assert!(item["file"].as_str().unwrap().contains("_8e16de2."));
            assert!(item["size"].as_u64().unwrap() > 0);
            for key in ["tree", "sha256"] {
                let digest = item[key].as_str().unwrap();
                assert!(digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit()));
            }
        }
    }
}
