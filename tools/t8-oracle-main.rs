//! Development-only launcher for the pinned T8 PC game compiler.
#[cfg(all(windows, target_arch = "x86_64"))]
mod t8_oracle;

fn main() {
    #[cfg(all(windows, target_arch = "x86_64"))]
    if let Err(error) = t8_oracle::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        eprintln!("t8-game-compiler requires Windows x64");
        std::process::exit(1);
    }
}
