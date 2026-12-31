// A regular Windows build includes both client architectures, also in the
// portable hub. No DLL is read from the user's directory during elevation.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let source = "../../sdk/game-rgb/logitech/provider.cpp";
        println!("cargo:rerun-if-changed={source}");
        let source = std::env::current_dir().unwrap().join(source);
        let out = std::env::var_os("OUT_DIR").unwrap();
        for (arch, target) in [("x86", "i686"), ("x64", "x86_64")] {
            let mut cl = find_msvc_tools::find(&format!("{target}-pc-windows-msvc"), "cl.exe")
                .expect("install MSVC Desktop C++ tools for x86 and x64");
            let status = cl
                .current_dir(&out)
                .args([
                    "/nologo",
                    "/std:c++17",
                    "/W4",
                    "/WX",
                    "/MT",
                    "/O2",
                    "/EHsc",
                    "/utf-8",
                    "/guard:cf",
                    "/LD",
                ])
                .arg(&source)
                .arg(format!("/Fengine_led_{arch}.dll"))
                .arg(format!("/Fongine_led_{arch}.obj"))
                .args([
                    "/link",
                    "/INCREMENTAL:NO",
                    "/GUARD:CF",
                    "/DYNAMICBASE",
                    "/NXCOMPAT",
                    "/Brepro",
                ])
                .status()
                .expect("run the MSVC compiler for the LED SDK");
            assert!(status.success(), "LED SDK provider build failed ({arch})");
        }
    }
}
