//! Standalone Windows x64 development oracle; not linked into hvk-tool.
use std::os::windows::ffi::OsStrExt;
use std::{
    env,
    ffi::{CStr, CString, OsStr, c_char, c_void},
    fs,
    io::Write,
    path::PathBuf,
};

#[path = "havok-dll-patches.rs"]
mod patches;

type State = c_void;
type Writer = unsafe extern "C" fn(*mut State, *const c_void, usize, *mut c_void) -> i32;

// Layouts verified against this DLL's PDB through IDA. Use the DLL constructors.
#[repr(C)]
struct CompilerSettings {
    emit_struct: i32,
    strip_names: *const *const c_char,
    global_memoization: i32,
    memo_testing: i32,
    sharing_format: i32,
    int_literals: i32,
    debug_map: *const c_void,
}
#[repr(C)]
struct StateSettings {
    gc_pause: i32,
    gc_step: i32,
    allocator: *const c_void,
    allocator_data: *mut c_void,
    panic: *const c_void,
    logger: *const c_void,
    name: *const c_char,
    registry_size: u32,
    global_size: u32,
    string_table_size: u32,
    compiler: CompilerSettings,
    debugger: *mut c_void,
    heap_assertion_frequency: i32,
    gc_policy: *const c_void,
    sharing_mode: i32,
    endianness: i32,
    weak_stack_size: u32,
}
const _: () = assert!(size_of::<CompilerSettings>() == 40);
const _: () = assert!(size_of::<StateSettings>() == 144);
const _: () = assert!(std::mem::offset_of!(StateSettings, compiler) == 0x40);
const _: () = assert!(std::mem::offset_of!(StateSettings, endianness) == 0x84);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(path: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    fn FreeLibrary(module: *mut c_void) -> i32;
    fn VirtualProtect(address: *mut c_void, size: usize, protection: u32, old: *mut u32) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn FlushInstructionCache(process: *mut c_void, address: *const c_void, size: usize) -> i32;
}
struct Module(*mut c_void);
impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
impl Module {
    unsafe fn symbol<T: Copy>(&self, name: &CStr) -> Result<T, String> {
        let address = unsafe { GetProcAddress(self.0, name.as_ptr()) };
        if address.is_null() {
            return Err(format!("missing export {}", name.to_string_lossy()));
        }
        assert_eq!(size_of::<T>(), size_of::<*mut c_void>());
        Ok(unsafe { std::mem::transmute_copy(&address) })
    }
}
struct StateGuard(*mut State, unsafe extern "C" fn(*mut State));
impl Drop for StateGuard {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
struct Output {
    bytes: Vec<u8>,
    failed: bool,
}
unsafe extern "C" fn writer(
    _: *mut State,
    data: *const c_void,
    length: usize,
    user: *mut c_void,
) -> i32 {
    let out = unsafe { &mut *(user as *mut Output) };
    if length == 0 {
        return 0;
    }
    if data.is_null()
        || length > (256 * 1024 * 1024usize).saturating_sub(out.bytes.len())
        || out.bytes.try_reserve(length).is_err()
    {
        out.failed = true;
        return 1;
    }
    out.bytes
        .extend_from_slice(unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length) });
    0
}
fn run() -> Result<(), String> {
    if !cfg!(target_pointer_width = "64") {
        return Err("requires Windows x64".into());
    }
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() < 4 {
        return Err("usage: havok-dll-compiler.exe DLL INPUT OUTPUT CHUNK_PATH [--profile native|t6-experimental] [--strip none|all] [--memoization off|on] [--structs off|on]".into());
    }
    let mut strip = 2;
    let mut memo = 0;
    let mut structs = 0;
    let mut patched = false;
    for pair in args[4..].chunks(2) {
        if pair.len() != 2 {
            return Err("option requires a value".into());
        }
        let flag = pair[0].to_str().ok_or("invalid option")?;
        let value = pair[1].to_str().ok_or("invalid option value")?;
        match (flag, value) {
            ("--profile", "native") => patched = false,
            ("--profile", "t6-experimental") => patched = true,
            ("--strip", "none") => strip = 0,
            ("--strip", "all") => strip = 2,
            ("--memoization", "off") => memo = 0,
            ("--memoization", "on") => memo = 1,
            ("--structs", "off") => structs = 0,
            ("--structs", "on") => structs = 1,
            _ => return Err(format!("invalid option: {flag} {value}")),
        }
    }
    let dll = fs::canonicalize(&args[0]).map_err(|e| e.to_string())?;
    if patched {
        if strip != 2 || memo != 0 || structs != 0 {
            return Err(
                "experimental T6 patches require --strip all --memoization off --structs off"
                    .into(),
            );
        }
        patches::verify_dll(&dll)?;
    }
    let dll_wide: Vec<_> = OsStr::new(&dll).encode_wide().chain(Some(0)).collect();
    let input = PathBuf::from(&args[1]);
    if fs::metadata(&input).map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024 {
        return Err("input exceeds 64 MiB".into());
    }
    let mut source = fs::read(&input).map_err(|e| e.to_string())?;
    if source.starts_with(b"\x1bLua") {
        return Err("input must be source Lua".into());
    }
    if patched && source.starts_with(b"#!") {
        // Match Lua file-loader shebang handling; loadbuffer itself rejects it.
        for byte in source.iter_mut().take_while(|byte| **byte != b'\n') {
            *byte = b' ';
        }
    }
    let chunk = args[3].to_str().ok_or("chunk path must be UTF-8")?;
    let chunk =
        CString::new(format!("@{}", chunk.trim_start_matches('@'))).map_err(|e| e.to_string())?;
    unsafe {
        let module = Module(LoadLibraryExW(
            dll_wide.as_ptr(),
            std::ptr::null_mut(),
            0x100 | 0x1000,
        ));
        if module.0.is_null() {
            return Err(format!(
                "LoadLibraryExW: {}",
                std::io::Error::last_os_error()
            ));
        }
        if patched {
            patches::install(&module)?;
        }
        let ctor: unsafe extern "C" fn(*mut StateSettings) =
            module.symbol(c"??0HksStateSettings@@QEAA@XZ")?;
        let new: unsafe extern "C" fn(*const StateSettings) -> *mut State =
            module.symbol(c"?hks_newstate@@YAPEAUlua_State@@AEBVHksStateSettings@@@Z")?;
        let close = module.symbol(c"?lua_close@@YAXPEAUlua_State@@@Z")?;
        let load: unsafe extern "C" fn(
            *mut State,
            *const CompilerSettings,
            *const u8,
            usize,
            *const c_char,
        ) -> i32 = module
            .symbol(c"?hksL_loadbuffer@@YAHPEAUlua_State@@AEBUHksCompilerSettings@@PEBD_K2@Z")?;
        let dump: unsafe extern "C" fn(*mut State, Writer, *mut c_void, i32) -> i32 = module
            .symbol(
                c"?hks_dump@@YAHPEAUlua_State@@P6AH0PEBX_KPEAX@Z3W4HksBytecodeStrippingLevel@@@Z",
            )?;
        let string: unsafe extern "C" fn(*mut State, i32, *mut usize) -> *const c_char =
            module.symbol(c"?lua_tolstring@@YAPEBDPEAUlua_State@@HPEA_K@Z")?;
        let mut settings = std::mem::MaybeUninit::<StateSettings>::zeroed();
        ctor(settings.as_mut_ptr());
        let mut settings = settings.assume_init();
        settings.endianness = 2; // HKS_BYTECODE_LITTLE_ENDIAN
        settings.sharing_mode = 0;
        settings.compiler.global_memoization = memo;
        settings.compiler.emit_struct = structs;
        let raw_state = new(&settings);
        if raw_state.is_null() {
            return Err("state creation failed".into());
        }
        let state = StateGuard(raw_state, close);
        let status = load(
            state.0,
            &settings.compiler,
            source.as_ptr(),
            source.len(),
            chunk.as_ptr(),
        );
        if status != 0 {
            let mut length = 0;
            let error = string(state.0, -1, &mut length);
            let message = if error.is_null() {
                "no error string".into()
            } else {
                String::from_utf8_lossy(std::slice::from_raw_parts(error.cast::<u8>(), length))
                    .into_owned()
            };
            return Err(format!("compiler status {status}: {message}"));
        }
        let mut output = Output {
            bytes: Vec::new(),
            failed: false,
        };
        let status = dump(state.0, writer, (&mut output as *mut Output).cast(), strip);
        if status != 0 || output.failed {
            return Err(format!("dump failed: {status}"));
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&args[2])
            .map_err(|e| e.to_string())?;
        file.write_all(&output.bytes).map_err(|e| e.to_string())?;
        println!(
            "Compiled {} bytes; header {:02x?}",
            output.bytes.len(),
            &output.bytes[..output.bytes.len().min(14)]
        );
    }
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
