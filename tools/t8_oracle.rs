//! Invokes the unmodified compiler/serializer in one pinned local shipping game dump.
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

const IMAGE_BASE: usize = 0x7ff7b2e40000;
const IMAGE_SIZE: usize = 0x14079000;
const DUMP_SHA256: &str = "03149419d0775a904109923af87e01b1c5173d34681fba293682ad81eb6867db";
const OUTPUT_LIMIT: usize = 256 * 1024 * 1024;

#[derive(Parser)]
#[command(about = "Compile source using a pinned local T8 shipping-game memory dump")]
struct Args {
    /// Unpacked shipping game image from the verified build
    image: PathBuf,
    /// Lua source file (at most 64 MiB); compiled code is never executed
    input: PathBuf,
    /// New output file; existing files are protected
    output: PathBuf,
    /// Logical source path without the leading @
    chunk_path: String,
    /// Enable hi integer literal syntax (this build rejects hl)
    #[arg(long)]
    integer_literals: bool,
    /// Preserve debug information instead of stripping all
    #[arg(long)]
    debug: bool,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn VirtualAlloc(address: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn VirtualProtect(address: *mut c_void, size: usize, protect: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(process: *mut c_void, address: *const c_void, size: usize) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn LoadLibraryExW(path: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    fn GetProcessHeap() -> *mut c_void;
    fn HeapAlloc(heap: *mut c_void, flags: u32, size: usize) -> *mut c_void;
    fn HeapReAlloc(heap: *mut c_void, flags: u32, block: *mut c_void, size: usize) -> *mut c_void;
    fn HeapFree(heap: *mut c_void, flags: u32, block: *mut c_void) -> i32;
    fn FlsAlloc(callback: *const c_void) -> u32;
    fn RtlAddFunctionTable(table: *mut c_void, count: u32, base: u64) -> u8;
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
fn u64_at(bytes: &[u8], offset: usize) -> Result<u64, String> {
    Ok(u64::from_le_bytes(read(bytes, offset)?))
}

/// Fixed-base mapping is deliberate: snapshots also contain absolute pointers
/// in initialized data. Relocating only PE fixups would not make this safe.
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
    fn load(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        let hash = format!("{:x}", Sha256::digest(&bytes));
        if hash != DUMP_SHA256 {
            return Err(format!(
                "unsupported shipping game dump SHA-256: {hash}; expected {DUMP_SHA256}"
            ));
        }
        let nt = u32_at(&bytes, 60)? as usize;
        let opt = nt + 24;
        if &read::<4>(&bytes, nt)? != b"PE\0\0"
            || u16_at(&bytes, nt + 4)? != 0x8664
            || u16_at(&bytes, opt)? != 0x20b
            || u64_at(&bytes, opt + 24)? != IMAGE_BASE as u64
            || u32_at(&bytes, opt + 56)? as usize != IMAGE_SIZE
        {
            return Err("pinned PE layout mismatch".into());
        }
        let base = unsafe { VirtualAlloc(IMAGE_BASE as *mut _, IMAGE_SIZE, 0x3000, 0x04) };
        if base as usize != IMAGE_BASE {
            return Err(win_error(
                "cannot reserve shipping-game image at 0x7ff7b2e40000",
            ));
        }
        let image = Self(base.cast());
        let headers = u32_at(&bytes, opt + 60)? as usize;
        image.copy(&bytes, 0, 0, headers)?;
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
        // Rebind every IAT entry; a snapshot's old process addresses are invalid.
        let mut descriptor = u32_at(&bytes, opt + 120)? as usize;
        loop {
            let d = unsafe { std::slice::from_raw_parts(image.at(descriptor, 20)?, 20) };
            let name = u32_at(d, 12)? as usize;
            if name == 0 {
                break;
            }
            let library_name = image.string(name)?.to_str().map_err(|e| e.to_string())?;
            let blocked = [
                "oo2core_6_win64.dll",
                "bink2w64.dll",
                "rev.runtime.dll",
                "vivoxsdk.dll",
            ]
            .iter()
            .any(|x| library_name.eq_ignore_ascii_case(x));
            let wide: Vec<_> = std::ffi::OsStr::new(library_name)
                .encode_wide()
                .chain(Some(0))
                .collect();
            let library = if blocked {
                ptr::null_mut()
            } else {
                unsafe { LoadLibraryExW(wide.as_ptr(), ptr::null_mut(), 0x800) }
            };
            if !blocked && library.is_null() {
                return Err(win_error(&format!("load system import {library_name}")));
            }
            let mut names = u32_at(d, 0)? as usize;
            let mut slots = u32_at(d, 16)? as usize;
            if names == 0 {
                return Err("snapshot lacks original import names".into());
            }
            loop {
                let thunk = unsafe { ptr::read_unaligned(image.at(names, 8)?.cast::<u64>()) };
                if thunk == 0 {
                    break;
                }
                let symbol = if thunk >> 63 != 0 {
                    (thunk as usize & 0xffff) as *const c_char
                } else {
                    image.string(thunk as usize + 2)?.as_ptr()
                };
                let address = if blocked {
                    unavailable_game_service as *const () as *mut c_void
                } else {
                    unsafe { GetProcAddress(library, symbol) }
                };
                if address.is_null() {
                    return Err(win_error(&format!("resolve import in {library_name}")));
                }
                unsafe {
                    ptr::write_unaligned(image.at(slots, 8)?.cast::<*mut c_void>(), address);
                }
                names += 8;
                slots += 8;
            }
            descriptor += 20;
        }
        // Recreate process-specific CRT state from the snapshot. Keep its
        // encoding cookie, but rebind encoded FlsGetValue/FlsSetValue entries.
        let fls = unsafe { FlsAlloc(ptr::null()) };
        if fls == u32::MAX {
            return Err(win_error("allocate CRT FLS index"));
        }
        unsafe {
            ptr::write(
                image.at(0x12d576c8, 8)?.cast::<*mut c_void>(),
                GetProcessHeap(),
            );
            ptr::write(image.at(0x5a869e0, 4)?.cast::<u32>(), fls);
            ptr::write(
                image.at(0x12d56fa8, 8)?.cast::<usize>(),
                IMAGE_BASE + 0x5a869f0,
            );
            let cookie = ptr::read(image.at(0x5a864e8, 8)?.cast::<u64>());
            let kernel: Vec<_> = "kernel32.dll\0".encode_utf16().collect();
            let library = LoadLibraryExW(kernel.as_ptr(), ptr::null_mut(), 0x800);
            if library.is_null() {
                return Err(win_error("load kernel32 for CRT thunks"));
            }
            for (slot, name) in [(5, c"FlsGetValue"), (6, c"FlsSetValue")] {
                let address = GetProcAddress(library, name.as_ptr());
                if address.is_null() {
                    return Err(win_error("resolve CRT FLS thunk"));
                }
                let encoded = (address as u64).rotate_left((cookie & 63) as u32) ^ cookie;
                ptr::write(image.at(0x12d57480 + slot * 8, 8)?.cast::<u64>(), encoded);
                // A second linked CRT copy serves exception/longjmp cleanup.
                // Its FLS slots are 2/3 rather than the allocator CRT's 5/6.
                ptr::write(
                    image.at(0x12d56ac0 + (slot - 3) * 8, 8)?.cast::<u64>(),
                    encoded,
                );
            }
        }
        // Restore the original image's section protections.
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
        let unwind = u32_at(&bytes, opt + 136)? as usize;
        let unwind_size = u32_at(&bytes, opt + 140)? as usize;
        if !unwind_size.is_multiple_of(12) {
            return Err("invalid unwind table".into());
        }
        unsafe {
            if RtlAddFunctionTable(
                image.at(unwind, unwind_size)?.cast(),
                (unwind_size / 12) as u32,
                IMAGE_BASE as u64,
            ) == 0
            {
                return Err("register image unwind table failed".into());
            }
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

/// Compiler-only execution never calls game service DLLs or starts Shield.
unsafe extern "C" fn unavailable_game_service() -> ! {
    eprintln!("unexpected game-service call in T8 compiler-only harness");
    std::process::exit(2);
}

type Allocator = unsafe extern "C" fn(*mut c_void, *mut c_void, usize, usize) -> *mut c_void;

/// Shipping T8 options, copied by the parser constructor. Reserved state
/// fields and these offsets were checked independently for this image.
#[repr(C)]
#[derive(Default)]
struct CompilerSettings {
    emit_struct: i32,
    strip_names: *const *const c_char,
    sharing_format: i32,
    integer_literals: i32,
    debug_map: *const c_void,
}

/// Only independently verified fields are named; the constructor owns all
/// reserved fields. Do not substitute the standalone DLL's 144-byte layout.
#[repr(C)]
struct Settings {
    reserved_prefix: [u8; 24],
    allocator: Allocator,
    allocator_data: *mut c_void,
    reserved_callbacks_tables: [u8; 40],
    compiler: CompilerSettings,
    reserved_debug_gc: [u8; 24],
    sharing_mode: i32,
    endianness: i32,
    reserved_tail: [u8; 8],
}
const _: () = assert!(size_of::<CompilerSettings>() == 32);
const _: () = assert!(std::mem::offset_of!(CompilerSettings, integer_literals) == 20);
const _: () = assert!(size_of::<Settings>() == 152);
const _: () = assert!(std::mem::offset_of!(Settings, compiler) == 80);
const _: () = assert!(std::mem::offset_of!(Settings, sharing_mode) == 136);
const _: () = assert!(std::mem::offset_of!(Settings, endianness) == 140);

/// Zero-initialized 16-byte aligned storage also clears the new state's
/// profiling context before the game reads it on its first allocation.
unsafe extern "C" fn allocator(
    _: *mut c_void,
    block: *mut c_void,
    _: usize,
    size: usize,
) -> *mut c_void {
    unsafe {
        let heap = GetProcessHeap();
        if size == 0 {
            if !block.is_null() {
                HeapFree(heap, 0, block);
            }
            ptr::null_mut()
        } else if block.is_null() {
            HeapAlloc(heap, 8, size)
        } else {
            HeapReAlloc(heap, 8, block, size)
        }
    }
}
struct Output {
    bytes: Vec<u8>,
    failed: bool,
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
    let image = Image::load(&path)?;
    unsafe {
        let mut settings = std::mem::MaybeUninit::<Settings>::zeroed();
        let ctor: extern "C" fn(*mut Settings) = image.function(0x3743400);
        ctor(settings.as_mut_ptr());
        let mut settings = settings.assume_init();
        settings.allocator = allocator;
        settings.allocator_data = ptr::null_mut();
        settings.compiler = CompilerSettings {
            integer_literals: if args.integer_literals { 3 } else { 0 },
            ..CompilerSettings::default()
        };
        settings.sharing_mode = 0;
        settings.endianness = 2;
        let new: extern "C" fn(*const Settings) -> *mut c_void = image.function(0x3754b10);
        let state = new(&settings);
        if state.is_null() {
            return Err("game state creation failed".into());
        }
        let load: extern "C" fn(*mut c_void, *const u8, *const u8, usize, *const c_char) -> i32 =
            image.function(0x3756210);
        let status = load(
            state,
            (&settings.compiler as *const CompilerSettings).cast(),
            source.as_ptr(),
            source.len(),
            name.as_ptr(),
        );
        if status != 0 {
            let string: extern "C" fn(*mut c_void, *const c_void, *mut usize) -> *const u8 =
                image.function(0x3755730);
            let top = ptr::read(state.cast::<u8>().add(72).cast::<usize>());
            let mut length = 0;
            let object = top.checked_sub(16).ok_or("invalid compiler error stack")?;
            let error = string(state, object as *const c_void, &mut length);
            let message = if error.is_null() || length > 1024 * 1024 {
                "no diagnostic".into()
            } else {
                String::from_utf8_lossy(std::slice::from_raw_parts(error, length)).into_owned()
            };
            return Err(format!("canonical compiler status {status}: {message}"));
        }
        let mut output = Output {
            bytes: Vec::new(),
            failed: false,
        };
        type Writer = unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut c_void) -> i32;
        let dump: extern "C" fn(*mut c_void, Writer, *mut c_void, i32) -> i32 =
            image.function(0x3756370);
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
            "T8 PC shipping game: {} bytes; SHA-256 {:x}; image {DUMP_SHA256}",
            output.bytes.len(),
            Sha256::digest(&output.bytes)
        );
    }
    Ok(())
}
