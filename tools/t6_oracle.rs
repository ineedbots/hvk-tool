//! Invokes the unmodified compiler/serializer in one pinned local game executable.
//!
//! The image never receives its process entry point or TLS callbacks. Each CLI
//! invocation owns a fresh image/state; Windows reclaims them on process exit.
use clap::Parser;
use sha2::{Digest, Sha256};
use std::{
    ffi::{CStr, CString, c_char, c_void},
    fs,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr,
};

const IMAGE_BASE: usize = 0x400000;
const IMAGE_SIZE: usize = 0x3fec000;
const DUMP_SHA256: &str = "770318175f0161aa7a1ff0f9a5530336836a99e72900d7608a63973e56004adf";
const OUTPUT_LIMIT: usize = 256 * 1024 * 1024;

// The PE loader reserves this storage before any user-mode heap allocations.
std::arch::global_asm!(
    ".section .payload,\"bw\"",
    ".globl _HVK_T6_IMAGE",
    "_HVK_T6_IMAGE:",
    ".zero {size}",
    size = const IMAGE_SIZE,
);
unsafe extern "C" {
    static mut HVK_T6_IMAGE: [u8; IMAGE_SIZE];
}

#[derive(Parser)]
#[command(about = "Compile source using a pinned local T6 multiplayer executable")]
struct Args {
    /// Unmodified t6mp.exe from the verified build
    image: PathBuf,
    /// Lua source file (at most 64 MiB); compiled code is never executed
    input: PathBuf,
    /// New output file; existing files are protected
    output: PathBuf,
    /// Logical source path without the leading @
    chunk_path: String,
    /// Game directory containing binkw32.dll and other imported libraries
    #[arg(long)]
    game_dir: PathBuf,
    /// Enable hi literals (this game build rejects hl literals)
    #[arg(long)]
    integer_literals: bool,
    /// Preserve debug information instead of stripping all
    #[arg(long)]
    debug: bool,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn VirtualProtect(address: *mut c_void, size: usize, protect: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(process: *mut c_void, address: *const c_void, size: usize) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn LoadLibraryExW(path: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
}

fn win_error(operation: &str) -> String {
    format!("{operation}: {}", std::io::Error::last_os_error())
}

/// Checked file reads used before trusting any PE field as an address.
fn read<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N], String> {
    bytes
        .get(offset..offset.checked_add(N).ok_or("offset overflow")?)
        .ok_or("truncated PE field")?
        .try_into()
        .map_err(|_| "PE field size".into())
}
fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(read(bytes, offset)?))
}
fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(read(bytes, offset)?))
}

/// The harness PE reserves the non-relocatable game image before startup.
struct Image(*mut u8);
impl Image {
    fn at(&self, rva: usize, size: usize) -> Result<*mut u8, String> {
        if rva.checked_add(size).is_none_or(|end| end > IMAGE_SIZE) {
            return Err(format!("RVA outside pinned image: {rva:#x}"));
        }
        Ok(unsafe { self.0.add(rva) })
    }
    fn string(&self, rva: usize) -> Result<&CStr, String> {
        let start = self.at(rva, 1)?;
        let bytes = unsafe { std::slice::from_raw_parts(start, IMAGE_SIZE - rva) };
        CStr::from_bytes_until_nul(bytes).map_err(|_| "unterminated image string".into())
    }
    unsafe fn function<T: Copy>(&self, rva: usize) -> T {
        assert_eq!(size_of::<T>(), size_of::<*mut u8>());
        let pointer = unsafe { self.0.add(rva) };
        unsafe { std::mem::transmute_copy(&pointer) }
    }
    fn load(path: &Path, game_dir: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        let hash = format!("{:x}", Sha256::digest(&bytes));
        if hash != DUMP_SHA256 {
            return Err(format!(
                "unsupported game executable SHA-256: {hash}; expected {DUMP_SHA256}"
            ));
        }
        let nt = u32_at(&bytes, 60)? as usize;
        let opt = nt + 24;
        if &read::<4>(&bytes, nt)? != b"PE\0\0"
            || u16_at(&bytes, nt + 4)? != 0x14c
            || u16_at(&bytes, opt)? != 0x10b
            || u32_at(&bytes, opt + 28)? as usize != IMAGE_BASE
            || u32_at(&bytes, opt + 56)? as usize != IMAGE_SIZE
        {
            return Err("pinned PE layout mismatch".into());
        }
        let payload = ptr::addr_of_mut!(HVK_T6_IMAGE) as *mut u8 as usize;
        if payload != IMAGE_BASE + 0x1000 {
            return Err(format!("unexpected payload layout: {payload:#x}"));
        }
        let base = IMAGE_BASE as *mut c_void;
        let image = Self(base.cast());
        // Keep the harness's PE headers intact for normal process teardown.
        let sections = opt + u16_at(&bytes, nt + 20)? as usize;
        let count = u16_at(&bytes, nt + 6)? as usize;
        for i in 0..count {
            let section = sections + 40 * i;
            image.copy(
                &bytes,
                u32_at(&bytes, section + 12)? as usize,
                u32_at(&bytes, section + 20)? as usize,
                u32_at(&bytes, section + 16)? as usize,
            )?;
        }
        // Rebind every IAT entry; the executable's imports before invoking game code.
        let mut descriptor = u32_at(&bytes, opt + 104)? as usize;
        loop {
            let d = unsafe { std::slice::from_raw_parts(image.at(descriptor, 20)?, 20) };
            let name = u32_at(d, 12)? as usize;
            if name == 0 {
                break;
            }
            let library_name = image.string(name)?.to_str().map_err(|e| e.to_string())?;
            let local = game_dir.join(library_name);
            let library_path = if local.is_file() {
                local
            } else {
                PathBuf::from(library_name)
            };
            let wide: Vec<_> = library_path
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect();
            let steam = library_name.eq_ignore_ascii_case("steam_api.dll");
            let library = if steam {
                ptr::null_mut()
            } else {
                unsafe { LoadLibraryExW(wide.as_ptr(), ptr::null_mut(), 0) }
            };
            if !steam && library.is_null() {
                return Err(win_error(&format!("load import library {library_name}")));
            }
            let mut names = u32_at(d, 0)? as usize;
            let mut slots = u32_at(d, 16)? as usize;
            if names == 0 {
                return Err("executable lacks original import names".into());
            }
            loop {
                let thunk = unsafe { ptr::read_unaligned(image.at(names, 4)?.cast::<u32>()) };
                if thunk == 0 {
                    break;
                }
                let symbol = if thunk >> 31 != 0 {
                    (thunk as usize & 0xffff) as *const c_char
                } else {
                    image.string(thunk as usize + 2)?.as_ptr()
                };
                let address = if steam {
                    unavailable_steam as *const () as *mut c_void
                } else {
                    unsafe { GetProcAddress(library, symbol) }
                };
                if address.is_null() {
                    return Err(win_error(&format!("resolve import in {library_name}")));
                }
                unsafe {
                    ptr::write_unaligned(image.at(slots, 4)?.cast::<*mut c_void>(), address);
                }
                names += 4;
                slots += 4;
            }
            descriptor += 20;
        }
        // Restore the original game section protections.
        for i in 0..count {
            let section = sections + 40 * i;
            let rva = u32_at(&bytes, section + 12)? as usize;
            let size = u32_at(&bytes, section + 8)?.max(u32_at(&bytes, section + 16)?) as usize;
            let flags = u32_at(&bytes, section + 36)?;
            let protection = match (flags & 0x20000000 != 0, flags & 0x80000000 != 0) {
                (true, true) => 0x40,
                (true, false) => 0x20,
                (false, true) => 0x04,
                (false, false) => 0x02,
            };
            let mut old = 0;
            if unsafe { VirtualProtect(image.at(rva, size)?.cast(), size, protection, &mut old) }
                == 0
            {
                return Err(win_error("protect image section"));
            }
        }
        unsafe {
            if FlushInstructionCache(GetCurrentProcess(), image.0.cast(), IMAGE_SIZE) == 0 {
                return Err(win_error("flush mapped image"));
            }
        }
        Ok(image)
    }
    fn copy(&self, bytes: &[u8], rva: usize, offset: usize, size: usize) -> Result<(), String> {
        let source = bytes
            .get(offset..offset.checked_add(size).ok_or("section overflow")?)
            .ok_or("section outside file")?;
        unsafe {
            ptr::copy_nonoverlapping(source.as_ptr(), self.at(rva, size)?, size);
        }
        Ok(())
    }
}

/// Steam APIs are outside the compiler path. Any unexpected call terminates
/// the harness rather than pretending a game service initialized successfully.
unsafe extern "C" fn unavailable_steam() -> ! {
    eprintln!("unexpected Steam API call in compiler-only harness");
    std::process::exit(2);
}

type Allocator = unsafe extern "C" fn(*mut c_void, *mut c_void, usize, usize) -> *mut c_void;
#[repr(C)]
#[derive(Default)]
/// Compiler ABI verified from the supplied x86 game symbols.
struct CompilerSettings {
    emit_struct: i32,
    strip_names: *const *const c_char,
    sharing_format: i32,
    integer_literals: i32,
    debug_map: *const c_void,
}
#[repr(C)]
/// Constructor-owned settings; reserved fields retain game defaults.
struct Settings {
    reserved_prefix: [u8; 16],
    allocator: Allocator,
    allocator_data: *mut c_void,
    reserved_callbacks_tables: [u8; 28],
    compiler: CompilerSettings,
    reserved_debug_gc: [u8; 12],
    sharing_mode: i32,
    endianness: i32,
}
const _: () = assert!(size_of::<CompilerSettings>() == 20);
const _: () = assert!(std::mem::offset_of!(CompilerSettings, integer_literals) == 12);
const _: () = assert!(size_of::<Settings>() == 92);
const _: () = assert!(std::mem::offset_of!(Settings, compiler) == 52);
const _: () = assert!(std::mem::offset_of!(Settings, sharing_mode) == 84);
const _: () = assert!(std::mem::offset_of!(Settings, endianness) == 88);

struct Output {
    bytes: Vec<u8>,
    failed: bool,
}
/// Release the game's FLS slot and locks before the host CRT exits.
struct CrtGuard(extern "C" fn());
impl Drop for CrtGuard {
    fn drop(&mut self) {
        (self.0)();
    }
}
unsafe extern "C" fn writer(
    _: *mut c_void,
    data: *const u8,
    size: usize,
    user: *mut c_void,
) -> i32 {
    let output = unsafe { &mut *user.cast::<Output>() };
    if size == 0 {
        return 0;
    }
    if data.is_null()
        || size > OUTPUT_LIMIT.saturating_sub(output.bytes.len())
        || output.bytes.try_reserve(size).is_err()
    {
        output.failed = true;
        return 1;
    }
    output
        .bytes
        .extend_from_slice(unsafe { std::slice::from_raw_parts(data, size) });
    0
}

pub fn run() -> Result<(), String> {
    let args = Args::parse();
    if args.output.try_exists().map_err(|e| e.to_string())? {
        return Err("output already exists".into());
    }
    if fs::metadata(&args.input).map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024 {
        return Err("source exceeds 64 MiB".into());
    }
    let source = fs::read(&args.input).map_err(|e| e.to_string())?;
    let path = args.image.canonicalize().map_err(|e| e.to_string())?;
    let name = CString::new(format!("@{}", args.chunk_path)).map_err(|e| e.to_string())?;
    let image = Image::load(
        &path,
        &args.game_dir.canonicalize().map_err(|e| e.to_string())?,
    )?;
    unsafe {
        let heap_init: extern "C" fn() -> i32 = image.function(0x684936);
        let mt_init: extern "C" fn() -> i32 = image.function(0x6819fc);
        if heap_init() == 0 || mt_init() == 0 {
            return Err("game CRT initialization failed".into());
        }
        let _crt = CrtGuard(image.function(0x6816db));
        let mut settings = std::mem::MaybeUninit::<Settings>::zeroed();
        let ctor: extern "thiscall" fn(*mut Settings) = image.function(0x1e3e80);
        ctor(settings.as_mut_ptr());
        let mut settings = settings.assume_init();
        settings.compiler = CompilerSettings {
            integer_literals: if args.integer_literals { 3 } else { 0 },
            ..CompilerSettings::default()
        };
        settings.sharing_mode = 0;
        settings.endianness = 2;
        let new: extern "C" fn(*const Settings) -> *mut c_void = image.function(0x8c50);
        let state = new(&settings);
        if state.is_null() {
            return Err("game state creation failed".into());
        }
        let load: extern "C" fn(*mut c_void, *const u8, *const u8, usize, *const c_char) -> i32 =
            image.function(0x1971e0);
        let status = load(
            state,
            (&settings.compiler as *const CompilerSettings).cast(),
            source.as_ptr(),
            source.len(),
            name.as_ptr(),
        );
        if status != 0 {
            let string: extern "C" fn(*mut c_void, i32) -> *const c_char = image.function(0x21c050);
            let error = string(state, -1);
            let message = if error.is_null() {
                "no diagnostic".into()
            } else {
                CStr::from_ptr(error).to_string_lossy().into_owned()
            };
            return Err(format!("canonical compiler status {status}: {message}"));
        }
        let mut output = Output {
            bytes: Vec::new(),
            failed: false,
        };
        type Writer = unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut c_void) -> i32;
        let dump: extern "C" fn(*mut c_void, Writer, *mut c_void, i32) -> i32 =
            image.function(0x120bc0);
        let status = dump(
            state,
            writer,
            (&mut output as *mut Output).cast(),
            if args.debug { 0 } else { 2 },
        );
        if status != 0 || output.failed {
            return Err(format!("canonical dump failed: {status}"));
        }
        hvk_tool::output::publish(&args.output, false, |file| {
            use std::io::Write;
            file.write_all(&output.bytes)?;
            Ok(())
        })
        .map_err(|e| e.to_string())?;
        println!(
            "T6 PC multiplayer: {} bytes; SHA-256 {:x}; image {DUMP_SHA256}",
            output.bytes.len(),
            Sha256::digest(&output.bytes)
        );
    }
    Ok(())
}
