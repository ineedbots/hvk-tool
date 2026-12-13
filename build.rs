//! Mark optional private corpus tests ignored unless configured or required.
//! Never embed local paths or read game files during compilation.
fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    for key in [
        "DECOMPILER_GAME",
        "DECOMPILER_FULL_PC",
        "DECOMPILER_STRESS",
        "DECOMPILER_GOLDENS",
        "PC64",
        "PS3",
        "PS4",
        "PS5",
        "WIIU",
        "XBOX360",
        "T7_PC_FASTFILES",
        "T7_PS4",
        "T8_PS4",
        "T8_PC",
    ] {
        println!("cargo::rustc-check-cfg=cfg(hvk_corpus, values(\"{key}\"))");
        let root = if key == "DECOMPILER_GOLDENS" {
            "HVK_GOLDEN_DIR".to_owned()
        } else {
            format!("HVK_{key}_ROOT")
        };
        let required = format!("HVK_REQUIRE_{key}");
        println!("cargo::rerun-if-env-changed={root}");
        println!("cargo::rerun-if-env-changed={required}");
        if std::env::var_os(root).is_some()
            || (!matches!(key, "DECOMPILER_GAME" | "DECOMPILER_FULL_PC")
                && std::env::var_os(required).is_some())
        {
            println!("cargo::rustc-cfg=hvk_corpus=\"{key}\"");
        }
    }
}
