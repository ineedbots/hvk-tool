//! Versioned C interface; see `include/hvk.h` for ownership and pointer contracts.
use hvk_tool::{Error, Result, assembly, bytecode, compiler::codegen, decompiler};
use std::{panic::catch_unwind, ptr, slice, str};

/// Borrowed bytes. NULL is allowed only when len is zero.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HvkBytes {
    pub data: *const u8,
    pub len: usize,
}

impl HvkBytes {
    /// # Safety
    /// Nonempty spans must reference readable, initialized memory for the call.
    unsafe fn read<'a>(self) -> Result<&'a [u8]> {
        if self.len > bytecode::MAX_BYTES {
            return Err(Error::new("input exceeds size limit"));
        }
        if self.len == 0 {
            return Ok(&[]);
        }
        if self.data.is_null() {
            return Err(Error::new("nonempty input has NULL data"));
        }
        Ok(unsafe { slice::from_raw_parts(self.data, self.len) })
    }
}

/// ABI v1 request. Fields and flags are documented in the public header.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HvkRequestV1 {
    pub operation: u32,
    pub flags: u32,
    pub target: HvkBytes,
    pub input: HvkBytes,
    pub chunk_path: HvkBytes,
    pub hash_names: HvkBytes,
    pub hash_map: HvkBytes,
}

/// Opaque owned result; release with hvk_result_free.
pub struct HvkResult {
    status: u32,
    bytes: Vec<u8>,
}

fn utf8(bytes: &[u8]) -> Result<&str> {
    str::from_utf8(bytes).map_err(|_| Error::new("expected UTF-8 text"))
}

unsafe fn run(request: HvkRequestV1) -> Result<Vec<u8>> {
    let allowed = match request.operation {
        1 | 3 | 4 => 1,
        2 => 2 | 4,
        _ => return Err(Error::new("unknown operation")),
    };
    if request.flags & !allowed != 0 {
        return Err(Error::new("unsupported flags for operation"));
    }
    let target_text = utf8(unsafe { request.target.read()? })?;
    let target = find_target(target_text)?;
    let input = unsafe { request.input.read()? };
    let path = utf8(unsafe { request.chunk_path.read()? })?;
    let names_bytes = unsafe { request.hash_names.read()? };
    let map_bytes = unsafe { request.hash_map.read()? };
    if request.operation != 2 && (!names_bytes.is_empty() || !map_bytes.is_empty()) {
        return Err(Error::new("hash dictionaries require decompile operation"));
    }
    match request.operation {
        1 => bytecode::write(&codegen::compile_for_target(
            input,
            path,
            request.flags & 1 != 0,
            target,
        )?),
        2 => {
            if request.flags & 2 != 0 && !map_bytes.is_empty() {
                return Err(Error::new("no-hash-map conflicts with hash_map"));
            }
            let chunk = bytecode::read_for_target(input, target)?;
            let names = decompiler::parse_hash_names(names_bytes)?;
            let mappings = if request.flags & 2 != 0 {
                Some(decompiler::XHashNames::default())
            } else if map_bytes.is_empty() {
                None
            } else {
                Some(decompiler::XHashNames::parse(map_bytes)?)
            };
            Ok(decompiler::decompile_with_options(
                &chunk,
                path,
                &decompiler::DecompileOptions {
                    verify: request.flags & 4 == 0,
                    hash_names: &names,
                    mappings: mappings.as_ref(),
                },
            )?
            .into_bytes())
        }
        3 => {
            let chunk = bytecode::read_for_target(input, target)?;
            Ok(if request.flags & 1 != 0 {
                assembly::disassemble_editable(&chunk)?
            } else {
                assembly::disassemble(&chunk)?
            }
            .into_bytes())
        }
        4 => {
            let text = utf8(input)?;
            let chunk = if request.flags & 1 != 0 {
                assembly::assemble_checked(text)?
            } else {
                assembly::assemble(text)?
            };
            if chunk.target != target {
                return Err(Error::new("assembly target differs from request target"));
            }
            bytecode::write(&chunk)
        }
        _ => unreachable!(),
    }
}

// Use the core's canonical names without freezing its Rust enum layout in the ABI.
fn find_target(name: &str) -> Result<bytecode::Target> {
    use bytecode::Target::*;
    [
        Pc, Xbox360, Ps4, Ps3, WiiU, Pc64, Ps5, T7Pc, T7Ps4, T7Ps4Hash2, T8Pc, T8Ps4,
    ]
    .into_iter()
    .find(|t| t.name() == name)
    .ok_or_else(|| Error::new("unknown target"))
}

/// Execute an in-memory operation, catching unwinding Rust panics.
/// # Safety
/// Request must be NULL or aligned/readable; its spans must obey HvkBytes' contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hvk_run_v1(request: *const HvkRequestV1) -> *mut HvkResult {
    let outcome = catch_unwind(|| {
        if request.is_null() {
            return Err(Error::new("NULL request"));
        }
        unsafe { run(*request) }
    });
    let (status, bytes) = match outcome {
        Ok(Ok(bytes)) => (0, bytes),
        Ok(Err(error)) => (1, error.to_string().into_bytes()),
        Err(_) => (2, b"internal Rust panic".to_vec()),
    };
    Box::into_raw(Box::new(HvkResult { status, bytes }))
}

/// Return 0 for success, 1 for error, 2 for panic, 3 for NULL.
/// # Safety
/// Result must be NULL or a live handle returned by hvk_run_v1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hvk_result_status(result: *const HvkResult) -> u32 {
    unsafe { result.as_ref() }.map_or(3, |r| r.status)
}

/// Borrow output bytes on success or UTF-8 diagnostic bytes on failure.
/// # Safety
/// Result must be NULL or a live handle returned by hvk_run_v1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hvk_result_bytes(result: *const HvkResult) -> HvkBytes {
    unsafe { result.as_ref() }.map_or(
        HvkBytes {
            data: ptr::null(),
            len: 0,
        },
        |r| HvkBytes {
            data: r.bytes.as_ptr(),
            len: r.bytes.len(),
        },
    )
}

/// Release a result and its output; NULL is a no-op.
/// # Safety
/// Non-NULL result must be live, allocated by this library, and freed exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hvk_result_free(result: *mut HvkResult) {
    if !result.is_null() {
        drop(unsafe { Box::from_raw(result) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(bytes: &[u8]) -> HvkBytes {
        HvkBytes {
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
    }

    #[test]
    fn no_verify_is_decompile_only_and_skips_the_final_check() {
        let mut chunk =
            codegen::compile_for_target(b"return 42", "test.lua", false, bytecode::Target::Pc)
                .unwrap();
        chunk.types.swap(0, 1);
        let bytes = bytecode::write(&chunk).unwrap();
        let mut request = HvkRequestV1 {
            operation: 2,
            flags: 0,
            target: span(b"t6-pc"),
            input: span(&bytes),
            chunk_path: span(b"test.lua"),
            hash_names: span(b""),
            hash_map: span(b""),
        };
        // All spans and handles remain alive through each call and each handle
        // is released once, after its diagnostic/output has been inspected.
        unsafe {
            let checked = hvk_run_v1(&request);
            assert_eq!(hvk_result_status(checked), 1);
            let diagnostic = hvk_result_bytes(checked).read().unwrap();
            assert!(utf8(diagnostic).unwrap().contains("not byte-identical"));
            hvk_result_free(checked);
            request.flags = 4;
            let unchecked = hvk_run_v1(&request);
            assert_eq!(hvk_result_status(unchecked), 0);
            assert!(!hvk_result_bytes(unchecked).read().unwrap().is_empty());
            hvk_result_free(unchecked);
            for operation in [1, 3, 4] {
                request.operation = operation;
                let rejected = hvk_run_v1(&request);
                assert_eq!(hvk_result_status(rejected), 1);
                let diagnostic = hvk_result_bytes(rejected).read().unwrap();
                assert!(utf8(diagnostic).unwrap().contains("unsupported flags"));
                hvk_result_free(rejected);
            }
        }
    }
}
