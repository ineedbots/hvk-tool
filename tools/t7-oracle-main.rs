//! Development-only entry point for the pinned T7 dedicated-server compiler.
#[cfg(all(windows, target_arch = "x86_64"))]
mod t7_oracle;

fn main() {
    #[cfg(all(windows, target_arch = "x86_64"))]
    if let Err(error) = t7_oracle::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        eprintln!("t7-game-compiler requires Windows x64");
        std::process::exit(1);
    }
}
