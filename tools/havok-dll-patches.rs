//! Build-specific serializer detours. Does not replace the DLL's Lua compiler.
use super::*;

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(
        handle: *mut *mut c_void,
        algorithm: *const u16,
        implementation: *const u16,
        flags: u32,
    ) -> i32;
    fn BCryptHash(
        handle: *mut c_void,
        secret: *const u8,
        secret_size: u32,
        input: *const u8,
        input_size: u32,
        output: *mut u8,
        output_size: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(handle: *mut c_void, flags: u32) -> i32;
}

pub fn verify_dll(path: &std::path::Path) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let expected = [
        0x08, 0xb4, 0xe0, 0x64, 0x7d, 0x75, 0x9b, 0x68, 0x3f, 0x26, 0x8a, 0xad, 0xa0, 0x71, 0xae,
        0xf2, 0xff, 0xd1, 0xcd, 0x88, 0x9c, 0x5c, 0x8b, 0x04, 0x86, 0x80, 0x36, 0xba, 0x6c, 0xe3,
        0xab, 0x05,
    ];
    let size = u32::try_from(bytes.len()).map_err(|_| "DLL too large")?;
    let algorithm: Vec<u16> = "SHA256\0".encode_utf16().collect();
    let mut handle = std::ptr::null_mut();
    let mut digest = [0u8; 32];
    unsafe {
        if BCryptOpenAlgorithmProvider(&mut handle, algorithm.as_ptr(), std::ptr::null(), 0) < 0 {
            return Err("cannot open SHA-256 provider".into());
        }
        let status = BCryptHash(
            handle,
            std::ptr::null(),
            0,
            bytes.as_ptr(),
            size,
            digest.as_mut_ptr(),
            32,
        );
        BCryptCloseAlgorithmProvider(handle, 0);
        if status < 0 {
            return Err("cannot hash DLL".into());
        }
    }
    if digest != expected {
        return Err("T6 patches refused: DLL SHA-256 does not match verified build".into());
    }
    Ok(())
}

#[repr(C)]
struct Serializer {
    state: *mut State,
    writer: Writer,
    user: *mut c_void,
    strip: i32,
    swap: i32,
    status: i32,
    prototypes: *mut c_void,
    seen: i32,
    previous: *mut c_void,
    offset: u64,
}
const _: () = assert!(size_of::<Serializer>() == 72);
const _: () = assert!(std::mem::offset_of!(Serializer, offset) == 0x40);
impl Serializer {
    unsafe fn emit(&mut self, data: &[u8]) {
        if self.status == 0 {
            self.status =
                unsafe { (self.writer)(self.state, data.as_ptr().cast(), data.len(), self.user) };
            self.offset += data.len() as u64;
        }
    }
}
unsafe extern "C" fn header(s: *mut Serializer) {
    let s = unsafe { &mut *s };
    if s.swap != 0 {
        s.status = 1;
        return;
    }
    unsafe {
        s.emit(&[0x1b, b'L', b'u', b'a', 0x51, 13, 1, 4, 4, 4, 4, 0, 0, 0]);
        s.emit(&13u32.to_le_bytes());
        for (id, name) in [
            "TNIL",
            "TBOOLEAN",
            "TLIGHTUSERDATA",
            "TNUMBER",
            "TSTRING",
            "TTABLE",
            "TFUNCTION",
            "TUSERDATA",
            "TTHREAD",
            "TIFUNCTION",
            "TCFUNCTION",
            "TUI64",
            "TSTRUCT",
        ]
        .iter()
        .enumerate()
        {
            s.emit(&(id as u32).to_le_bytes());
            s.emit(&((name.len() + 1) as u32).to_le_bytes());
            s.emit(name.as_bytes());
            s.emit(&[0]);
        }
    }
}
unsafe extern "C" fn size(s: *mut Serializer, value: u64) {
    let s = unsafe { &mut *s };
    if value > u32::MAX as u64 || s.swap != 0 {
        s.status = 1;
        return;
    }
    unsafe {
        s.emit(&(value as u32).to_le_bytes());
    }
}
unsafe extern "C" fn number(s: *mut Serializer, value: f64) {
    unsafe {
        (&mut *s).emit(&(value as f32).to_bits().to_le_bytes());
    }
}
unsafe fn intern(pointer: *const u8) -> &'static [u8] {
    if pointer.is_null() {
        return &[];
    }
    let length = unsafe { pointer.add(8).cast::<u64>().read() } & 0x3fff_ffff_ffff_ffff;
    // Pointers and lengths originate exclusively in the pinned DLL's live objects.
    unsafe { std::slice::from_raw_parts(pointer.add(0x14), length as usize) }
}
unsafe extern "C" fn debug(s: *mut Serializer, method: *const u8, _: *const c_void) {
    let s = unsafe { &mut *s };
    let info = unsafe { method.add(0x48).cast::<*const u8>().read() };
    unsafe {
        if info.is_null() {
            s.emit(&0u32.to_le_bytes());
            return;
        }
        let source = intern(info.add(0x28).cast::<*const u8>().read());
        let name = intern(info.add(0x30).cast::<*const u8>().read());
        let mut hash = 5381u32;
        for (i, &byte) in source.iter().chain(name.iter().take(511)).enumerate() {
            if i % 2 == 0 {
                hash = hash.wrapping_mul(33).wrapping_add(byte as i8 as i32 as u32);
            }
        }
        s.emit(&1u32.to_le_bytes());
        s.emit(&hash.to_le_bytes());
    }
}
unsafe extern "C" fn prototypes(_: *mut State, _: *mut c_void, s: *mut Serializer, seen: i32) {
    // T6 stripped chunks have no format-14 structure trailer. Reject actual structs.
    if seen != 0 {
        unsafe {
            (*s).status = 1;
        }
    }
}

unsafe extern "C" fn vararg(generator: *mut u8) {
    // Match T6's disabled LUA_COMPAT_VARARG: no implicit local `arg` slot.
    let function = unsafe { generator.add(0x7dd0).cast::<*mut u8>().read() };
    unsafe {
        function.add(0xf58).write(2);
    }
}

unsafe extern "C" fn literal(generator: *mut u8, value: f64) {
    unsafe {
        let function = generator.add(0x7dd0).cast::<*mut u8>().read();
        let expression = function.add(0x16f0).cast::<*mut u8>().read();
        if expression.is_null() {
            return;
        }
        expression.cast::<u32>().write(5);
        expression.add(0x38).cast::<i64>().write(-1);
        expression
            .add(0x58)
            .cast::<*mut u8>()
            .write(expression.add(0x3f));
        expression
            .add(0x50)
            .cast::<*mut u8>()
            .write(expression.add(0x40));
        expression
            .add(8)
            .cast::<f64>()
            .write(f64::from(value as f32));
        expression.add(0x60).cast::<u32>().write(3);
        expression
            .add(0x68)
            .cast::<*const c_void>()
            .write(std::ptr::null());
    }
}

unsafe extern "C" fn fold(_: *mut c_void, op: u32, left: *mut u8, right: *const u8) -> i32 {
    unsafe {
        for expression in [left.cast_const(), right] {
            if expression.cast::<u32>().read() != 5
                || expression.add(0x38).cast::<i32>().read() != -1
                || expression.add(0x3c).cast::<i32>().read() != -1
            {
                return 0;
            }
        }
        let a = left.add(8).cast::<f64>().read() as f32;
        let b = right.add(8).cast::<f64>().read() as f32;
        let result = match op {
            40 => a + b,
            42 => a - b,
            44 => a * b,
            46 if b != 0.0 => a / b,
            48 if b != 0.0 => (f64::from(a) - f64::from((a / b).floor()) * f64::from(b)) as f32,
            50 => f64::from(a).powf(f64::from(b)) as f32,
            53 => -a,
            _ => return 0,
        };
        if result.is_nan() {
            return 0;
        }
        left.add(8).cast::<f64>().write(f64::from(result));
    }
    1
}

pub unsafe fn install(module: &Module) -> Result<(), String> {
    // Full-file SHA-256 is checked before LoadLibrary; prologues are checked again
    // in loaded memory. Absolute jumps need no trampoline: each routine is replaced.
    let hooks: &[(usize, &[u8], *const ())] = &[
        (
            0x5a850,
            &[
                0x48, 0x8b, 0x81, 0xd0, 0x7d, 0x00, 0x00, 0x48, 0x8b, 0x90, 0xf0, 0x16,
            ],
            literal as *const (),
        ),
        (
            0x5ddd0,
            &[
                0x48, 0x89, 0x5c, 0x24, 0x08, 0x57, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8b,
            ],
            vararg as *const (),
        ),
        (
            0x2c0a0,
            &[
                0x40, 0x53, 0x48, 0x83, 0xec, 0x20, 0x41, 0x83, 0x38, 0x05, 0x49, 0x8b,
            ],
            fold as *const (),
        ),
        (
            0x2fb50,
            &[
                0x48, 0x89, 0x5c, 0x24, 0x10, 0x55, 0x48, 0x8b, 0xec, 0x48, 0x83, 0xec,
            ],
            header as *const (),
        ),
        (
            0x30d10,
            &[
                0x48, 0x89, 0x54, 0x24, 0x10, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79,
            ],
            size as *const (),
        ),
        (
            0x30780,
            &[
                0x40, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x1c, 0x00, 0x48, 0x8b,
            ],
            number as *const (),
        ),
        (
            0x2f6e0,
            &[
                0x40, 0x55, 0x53, 0x56, 0x57, 0x41, 0x57, 0x48, 0x8b, 0xec, 0x48, 0x83,
            ],
            debug as *const (),
        ),
        (
            0x30ab0,
            &[
                0x48, 0x89, 0x5c, 0x24, 0x08, 0x48, 0x89, 0x74, 0x24, 0x10, 0x55, 0x57,
            ],
            prototypes as *const (),
        ),
    ];
    for &(rva, expected, _) in hooks {
        let address = unsafe { module.0.cast::<u8>().add(rva) };
        if unsafe { std::slice::from_raw_parts(address, expected.len()) } != expected {
            return Err(format!("patch refused: unexpected prologue at RVA {rva:x}"));
        }
    }
    for &(rva, _, target) in hooks {
        let address = unsafe { module.0.cast::<u8>().add(rva) };
        let mut old = 0;
        if unsafe { VirtualProtect(address.cast(), 12, 0x40, &mut old) } == 0 {
            return Err(format!(
                "VirtualProtect: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut jump = [0u8; 12];
        jump[..2].copy_from_slice(&[0x48, 0xb8]);
        jump[2..10].copy_from_slice(&(target as u64).to_le_bytes());
        jump[10..].copy_from_slice(&[0xff, 0xe0]);
        unsafe {
            std::ptr::copy_nonoverlapping(jump.as_ptr(), address, 12);
        }
        let mut ignored = 0;
        let restored = unsafe { VirtualProtect(address.cast(), 12, old, &mut ignored) };
        let flushed = unsafe { FlushInstructionCache(GetCurrentProcess(), address.cast(), 12) };
        if restored == 0 || flushed == 0 {
            return Err("cannot finalize runtime patch".into());
        }
    }
    // Force the existing nonmemoized GETGLOBAL emission arm. The normal
    // memoization-off setting still emits DATA and two cache constants in CIV6.
    let branch = unsafe { module.0.cast::<u8>().add(0x7561b) };
    if unsafe { std::slice::from_raw_parts(branch, 2) } != [0x75, 0x4b] {
        return Err("patch refused: unexpected global-cache branch".into());
    }
    let mut old = 0;
    if unsafe { VirtualProtect(branch.cast(), 2, 0x40, &mut old) } == 0 {
        return Err("cannot patch global-cache branch".into());
    }
    unsafe {
        branch.write(0xeb);
    }
    let mut ignored = 0;
    let restored = unsafe { VirtualProtect(branch.cast(), 2, old, &mut ignored) };
    let flushed = unsafe { FlushInstructionCache(GetCurrentProcess(), branch.cast(), 2) };
    if restored == 0 || flushed == 0 {
        return Err("cannot finalize global-cache patch".into());
    }
    eprintln!(
        "Installed experimental T6 serializer, vararg, float-folding and global-cache patches"
    );
    Ok(())
}
