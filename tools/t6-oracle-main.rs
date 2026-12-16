//! Development entry point for the pinned 32-bit T6 game compiler.
#[cfg(all(windows, target_arch = "x86"))]
mod t6_oracle;

fn main() {
    #[cfg(all(windows, target_arch = "x86"))]
    if let Err(error) = t6_oracle::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
    #[cfg(not(all(windows, target_arch = "x86")))]
    {
        eprintln!(
            "t6-game-compiler requires Windows x86; build with --target i686-pc-windows-msvc"
        );
        std::process::exit(1);
    }
}
