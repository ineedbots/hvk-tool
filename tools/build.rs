//! Reserve T6's fixed image range ahead of the harness code and data.
fn main() {
    println!("cargo:rerun-if-env-changed=TARGET");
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
