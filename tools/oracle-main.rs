//! Cargo entry point for the Windows x64 development oracle.
#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "havok-dll-compiler.rs"]
mod oracle;

fn main() {
    #[cfg(all(windows, target_arch = "x86_64"))]
    oracle::main();

    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        eprintln!("havok-dll-compiler requires Windows x64");
        std::process::exit(1);
    }
}
