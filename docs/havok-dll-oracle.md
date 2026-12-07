# HavokScript DLL compiler harness

> Paths under `artifacts/` describe local development outputs. They are ignored
> by Git and are not included in release archives; regenerate them using the
> documented tools and your own reference inputs.

`tools/havok-dll-compiler.rs` implements a Windows x64 development executable
that loads a user-supplied HavokScript DLL. It compiles source without executing
the resulting Lua function. It is separate from the portable hvk-tool runtime.
No proprietary DLL, PDB, or disassembled code is distributed with the project.

For instrumented compiler coverage, deterministic stress inputs and differential
round trips, see [compiler-coverage.md](compiler-coverage.md).

## Build and invoke

Run from the repository root using the installed Windows x64 Rust toolchain:

```powershell
cargo build --locked --release -p hvk-dev-tools --target x86_64-pc-windows-msvc
New-Item -ItemType Directory -Force artifacts/windows | Out-Null
Copy-Item target/x86_64-pc-windows-msvc/release/havok-dll-compiler.exe artifacts/windows/havok-dll-compiler.exe
artifacts/windows/havok-dll-compiler.exe 'C:/path/to/HavokScript_Release.dll' input.lua output.luac ui/test.lua
```

The unpublished `hvk-dev-tools` workspace member owns the harness and its patch
module. `cargo fmt --all --check` and
`cargo clippy --workspace --all-targets --locked -- -D warnings` check these
alongside the main package. Windows CI checks the actual DLL implementation;
other platforms build a launcher that reports the Windows x64 requirement.
The snapshot helper is already compiled through the main package's
`decompiler_analysis` integration test. Default Cargo builds and release
archives continue to contain only `hvk-tool`.

The four positional arguments are the DLL path, source file, new output file,
and logical chunk path. The harness prefixes the chunk path with `@` for the
compiler. Output files must not already exist.

Optional arguments:

| Argument | Default | Effect |
| --- | --- | --- |
| `--profile native\|t6-experimental` | `native` | Use the original DLL or opt into build-specific in-memory patches. |
| `--strip none\|all` | `all` | Dump with stripping level 0 or 2. |
| `--memoization off\|on` | `off` | Disable or enable global memoization during compilation. |
| `--structs off\|on` | `off` | Disable or enable structure code emission. |

The harness uses the DLL's state-settings constructor, forces little-endian
output and disables bytecode sharing. Other fields retain constructor defaults.
Source is limited to 64 MiB and output to 256 MiB. Errors return a nonzero exit
status; syntax errors include the DLL's diagnostic.

## Verified ABI and provenance

DLL SHA-256:
`08b4e0647d759b683f268aada071aef2ffd1cd889c5c8b04868036ba6ce3ab05`.

IDA with the supplied symbols verified the x64 layouts: `HksCompilerSettings`
is 40 bytes and `HksStateSettings` is 144 bytes. Compile-time assertions protect
the sizes and important offsets. The harness resolves named exports, calls
`HksStateSettings::HksStateSettings`, `hks_newstate`, `hksL_loadbuffer`,
`hks_dump`, `lua_tolstring`, and `lua_close`, then unloads the DLL. It does not
use hardcoded function addresses. These layouts are specific to this build;
other DLL versions require independent ABI verification.

## Compatibility finding

The smoke input `local x = 2; return x + 3` compiled successfully to 318 bytes.
The actual DLL output header is:

```text
1b 4c 75 61 51 0e 01 04 08 04 08 00 0b 00
```

The corresponding T6 PC profile is:

```text
1b 4c 75 61 51 0d 01 04 04 04 04 00 00 00
```

This DLL emits format 14, 64-bit size fields and float64 numbers; T6 uses
format 13, 32-bit sizes and float32 numbers. Additional header differences
exist as shown. IDA inspection of `hks::BytecodeWriter::dumpHeader` shows the
format and widths are literal serializer constants, not exposed settings.
The settings permit endianness and sharing changes, not a T6 target switch.

The unmodified DLL is therefore not a T6 byte-equality oracle. hvk-tool correctly
rejects its native output as a different profile. Changing header bytes alone
does not convert the underlying serialization or compilation behavior.

## Experimental runtime T6 patches

```powershell
artifacts/windows/havok-dll-compiler.exe 'C:/path/to/HavokScript_Release.dll' input.lua output.luac ui/test.lua --profile t6-experimental
```

This mode modifies only the DLL image loaded into the harness process. It does
not edit the DLL on disk or another process. SHA-256 must match the pinned build
above, and each affected routine's prologue is checked in loaded memory. The
harness changes page protection with `VirtualProtect`, installs absolute jumps,
restores protection and flushes the instruction cache. Original entry points
are replaced completely; no partially relocated trampoline is used. The
global-cache patch changes an existing conditional branch to an unconditional
branch. The DLL unloads when the harness exits.

| RVA | Routine / change |
| --- | --- |
| `0x2fb50` | Emit the format-13 T6 header and canonical type table. |
| `0x30d10` | Serialize sizes as checked 32-bit values. |
| `0x30780` | Serialize numeric constants as float32. |
| `0x2f6e0` | Emit T6 source/function hashes using signed-byte stride-two DJB2. |
| `0x30ab0` | Omit the format-14 structure trailer; reject actual structure prototypes. |
| `0x5ddd0` | Disable the implicit Lua 5.0 `arg` local and use T6 vararg flags. |
| `0x2c0a0` | Fold arithmetic using T6 float32 operand/result precision and NaN rejection. |
| `0x5a850` | Round numeric literals before compilation and constant interning. |
| `0x7561b` | Select existing uncached global loads, omitting CIV6 cache DATA/constants. |

The implementation is in `tools/havok-dll-patches.rs`. These routines preserve
the pinned DLL's x64 object layouts; they do not turn its in-memory VM into a
32-bit or float32 VM. The emitted functions are never executed in this VM.
All other parsing, register allocation, control-flow construction, closure
generation and instruction optimization run in the DLL. The T6 mode requires
stripping all debug data, disabling structures and disabling global memoization.
The harness also blanks an initial shebang line to reproduce Lua file-loader
behavior, because its source-loading entry point accepts buffers.

## Reproducible verification

With the local C golden fixtures and native release executable available:

```powershell
tools/verify-havok-dll.ps1 -DllPath 'C:/path/to/HavokScript_Release.dll' -DumpRoot 'C:/path/to/t6-pc-dump'
```

Omit `-DumpRoot` to run only the C golden cases. `-GoldenRoot` overrides the
default `artifacts/golden` directory. `-ReportDirectory` selects a new output
directory; the default is a unique directory under `artifacts`. The script
builds the harness with warnings denied and records expected/actual SHA-256
values, errors, executable/source hashes, Rust version and DLL hashes before
and after. It exits unsuccessfully if any case differs. Corpus inputs must
match the tracked 1,170-file manifest before they are decompiled.

The full-PC check performs original bytecode → native decompiler → patched DLL
compiler → original-byte comparison. Native decompilation itself also requires
native recompile equality. The golden check compiles the original fixture source
with the patched DLL and compares directly with existing C-generated bytes,
using the original logical chunk path `test.lua`.

Verified on Windows against this pinned DLL:

- All 1,170 supplied PC chunks matched original bytes after native decompilation
  and patched-DLL compilation.
- The original scoreboard source produced the exact 37,947-byte target.
- All 144 C golden sources matched their original C-generated bytes. A
  float-rounding/constant-deduplication case and closure/vararg/loop smoke case
  also matched native T6 output.

The initial combined report is in the local ignored directory
`artifacts/havok-dll-verification/` (`report.tsv` and `provenance.json`).

This establishes compatibility for tested inputs, not universal correctness.
The patched DLL is a **modified reference**, not an untouched canonical T6
compiler. In particular, its numeric literal/folding and serializer routines
contain harness code, so agreement does not independently validate those
routines. Keep the pinned C compiler and original game bytecode as additional
references. Rare decimal conversion boundaries, other source combinations and
unsupported structure/integer-literal dialects require further testing.
