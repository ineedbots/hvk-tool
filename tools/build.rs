//! Keep the T6/T8 harnesses outside their fixed game-image mappings.
fn main() {
    println!("cargo:rerun-if-env-changed=TARGET");
    if std::env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-msvc") {
        // The T8 snapshot occupies a large range near Windows' randomized EXE
        // bases. Keep the harness itself outside that fixed mapping.
        for option in ["/BASE:0x140000000", "/DYNAMICBASE:NO"] {
            println!("cargo:rustc-link-arg-bin=t8-game-compiler={option}");
        }
    }
    if std::env::var("TARGET").as_deref() == Ok("i686-pc-windows-msvc") {
        for option in [
            "/BASE:0x400000",
            "/DYNAMICBASE:NO",
            "/SAFESEH:NO",
            "/MERGE:.text=.main",
            "/MERGE:.rdata=.clr",
            "/MERGE:.data=.cld",
            "/LAST:.main",
        ] {
            println!("cargo:rustc-link-arg-bin=t6-game-compiler={option}");
        }
    }
}
