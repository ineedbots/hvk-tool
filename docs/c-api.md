# C interface

The `hvk-ffi` workspace crate exports a versioned C ABI for all four operations
and every target supported by the Rust library. It performs no file I/O and
does not need a game runtime. Build it with:

```sh
cargo build --release --locked -p hvk-ffi
```

Include [`ffi/include/hvk.h`](../ffi/include/hvk.h). Windows produces
`target/release/hvk_ffi.dll`, its import library `hvk_ffi.dll.lib`, and a static
`hvk_ffi.lib`. Linux produces `libhvk_ffi.so` and `libhvk_ffi.a`. Use the library
matching the caller's architecture. Ordinary CLI builds do not build the FFI.

For dynamic linking on Windows, link the import library and place the DLL next
to your executable or on PATH. On Linux, link with `-lhvk_ffi` and configure the
loader search path (for example an application-relative rpath). For static
linking define `HVK_STATIC` and supply Rust's platform system dependencies; obtain
the exact list for your toolchain with:

```sh
cargo rustc --release --locked -p hvk-ffi --lib -- --print native-static-libs
```

## Example

```c
#include "hvk.h"
#include <string.h>

static HvkBytes span(const char *s) {
    HvkBytes b = {(const uint8_t *)s, strlen(s)};
    return b;
}

int main(void) {
    HvkRequestV1 request = {0};
    request.operation = HVK_COMPILE;
    request.target = span("t7-pc");
    request.chunk_path = span("ui/example.lua");
    request.input = span("return 42");
    HvkResult *result = hvk_run_v1(&request);
    uint32_t status = hvk_result_status(result);
    HvkBytes bytes = hvk_result_bytes(result);
    /* Copy/use bytes here: bytecode on success, UTF-8 diagnostic on failure. */
    (void)bytes;
    hvk_result_free(result);
    return status == HVK_OK ? 0 : 1;
}
```

Pass compiled bytecode as `input` to `HVK_DECOMPILE` or `HVK_DISASSEMBLE`.
Pass UTF-8 assembly to `HVK_ASSEMBLE`; its embedded target must match `target`.
Compilation and decompilation use the original logical `chunk_path`, just like
the CLI. Target names are the canonical names listed in the README.

Flags are specific to each operation: `HVK_INTEGER_LITERALS` for compilation,
`HVK_EDITABLE` for disassembly, `HVK_CHECK` for assembly, and `HVK_NO_HASH_MAP`
for T8 decompilation. `HVK_NO_VERIFY` skips final recompilation for decompilation
on any target; combine it with other decompile flags using bitwise OR.
Unknown flags are errors. T8 `hash_names` accepts the same
identifier-line dictionary as `--hash-names`; `hash_map` accepts the same CSV as
`--hash-map`. Leave both empty to use built-in display names, or use
`HVK_NO_HASH_MAP` for numeric output. Exact recompilation verification is enabled
by default. With `HVK_NO_VERIFY`, output is unverified; input validation, path
checks and recovery limits remain in effect. The v1 request layout is unchanged.
Libraries built before this flag was added reject it as an unsupported flag.

## Ownership and errors

Inputs are borrowed only during the synchronous call; no NUL termination is
needed. A NULL span is valid only with zero length. Each span is limited to
64 MiB. `hvk_run_v1` returns an opaque, independently owned result. Status zero
means output; nonzero means diagnostic bytes. Both are length-delimited, never
NUL-terminated. Output pointers remain valid until `hvk_result_free`; copy them
if needed afterward. Never free library allocations through the caller's CRT.

There is no global last-error state. Independent requests and result reads may
run concurrently, but freeing a result requires exclusive access. Rust unwinding
panics are caught and reported as `HVK_PANIC`. Allocation failures, aborting
panics and invalid caller pointers cannot be caught. The ABI requires valid,
aligned live pointers, standard C struct packing and the default C calling
convention. It does not expose Rust layouts, enums, strings or allocators.
The v1 request layout is frozen; a future layout requires a new entry point.

## C integration test

The real C caller checks both round trips across all 12 targets and validates
NULL handling, invalid flags/targets/source, and oversized input errors.

```sh
cargo build --locked -p hvk-ffi
cmake -S ffi/examples -B artifacts/ffi-smoke -DHVK_LIB_DIR=/absolute/path/to/target/debug
cmake --build artifacts/ffi-smoke --config Debug
ctest --test-dir artifacts/ffi-smoke -C Debug --output-on-failure
```

On Windows add `target/debug` to PATH before running CTest. The CI matrix runs
this dynamically linked caller on Windows and Linux.
