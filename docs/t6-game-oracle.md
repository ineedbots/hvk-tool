# T6 PC multiplayer compiler oracle

`t6-game-compiler.exe` invokes the statically linked HavokScript compiler and
serializer in the locally supplied `t6mp.exe` build. It is a separate Windows
x86 development executable. The portable Rust CLI never loads game code.

## Build and invoke

From the repository root on Windows with Visual Studio C++ tools installed:

```powershell
rustup target add i686-pc-windows-msvc
cargo build --locked --release --target i686-pc-windows-msvc -p hvk-dev-tools --bin t6-game-compiler
target/i686-pc-windows-msvc/release/t6-game-compiler.exe C:/local/t6mp.exe input.lua output.luac ui/test.lua --game-dir D:/local/BO2
```

Arguments are the pinned executable, source file, new output file, and logical
source path without `@`. `--game-dir` provides imported game libraries such as
`binkw32.dll`; system libraries must also be installed. The harness prefixes the
logical path with `@`. Existing output files are protected, source is limited
to 64 MiB and serialized output to 256 MiB. Lua is compiled but never executed.
`--debug` selects strip level 0 instead of default strip-all level 2.
`--integer-literals` enables the compiler's supported integer literal options.

Accepted executable SHA-256:

```text
770318175f0161aa7a1ff0f9a5530336836a99e72900d7608a63973e56004adf
```

Analysis used the supplied `t6_t6mp-win-v43_52` IDB. The important function
bytes match this executable on disk. No executable, DLL, game source or
disassembly is distributed. Other builds need independent ABI/address
verification, not just a replacement digest.

## Loading and ABI

The executable has no PE relocations and must run at base `0x400000`, with
image size `0x3fec000`. Ordinary x86 process allocations occupy that range
before a loader in `main` can reserve it. Following the layout used by the
supplied Plutonium bootstrapper, the Rust harness has an uninitialized PE
`.payload` section at `0x401000`; its own code/data follow the reservation.
`tools/build.rs` supplies the required fixed-base section/linker options.
The harness checks the payload address before copying game sections. The
reservation adds virtual space without megabytes of zero padding in the file.

The mapper preserves the harness's PE headers, copies the pinned game sections,
binds imports, restores game section protections and flushes the instruction
cache. Steam imports point to a terminating diagnostic: the compiler path
does not need Steam, and an unexpected Steam call must fail explicitly.
Other imported DLLs receive normal loader initialization, but the game process
entry point and game TLS callbacks are not invoked. Plutonium itself need not
be built, modified or run.

The harness initializes the game's CRT heap and threading state, then uses its
original allocator and state-settings constructor. A guard shuts down game
FLS/CRT locks before the host CRT exits; omitting this caused teardown faults
on syntax-error paths during initial development. A new process owns each
state and image. Windows reclaims remaining VM/image/private heap allocations;
this harness is not a reusable in-process library.

| Game VA | Role |
| --- | --- |
| `0x5e3e80` | `HksStateSettings` constructor, x86 `thiscall` |
| `0x408c50` | `hksi_hks_newstate`, `cdecl` |
| `0x5971e0` | `hksi_hksL_loadbuffer`, `cdecl` |
| `0x520bc0` | `hksi_hks_dump`, `cdecl` |
| `0x61c050` | `hksi_lua_tostring`, error diagnostics |
| `0xa84936` | CRT heap initialization |
| `0xa819fc` | CRT threading/FLS initialization |
| `0xa816db` | CRT threading/FLS shutdown |

Settings are 92 bytes, with the 20-byte compiler settings at offset 52.
Compiler sharing/int-literal/debug-map fields are at 8/12/16 within compiler
settings; state sharing/endianness are at 84/88. Static assertions protect
these sizes and offsets. Constructor defaults remain except disabled structure
emission, disabled sharing, explicit integer options and little-endian dumping.
Compiler and serializer instructions are unchanged. No game file on disk or
another process is patched.

## Reproduce verification

```powershell
cargo build --locked --release
python tools/generate-havok-stress.py --output artifacts/t6-game-stress
python tools/verify-game-compiler.py --target t6-pc --image C:/local/t6mp.exe --game-dir D:/local/BO2 --stress artifacts/t6-game-stress --output artifacts/t6-game-verification
```

The output directory must be new. `--oracle`, `--native` and `--jobs` customize
executable paths and parallel processes. Each process has a 30-second timeout.
The report preserves source/canonical/native/recovered outputs, diagnostics,
per-case results and image/tool/source hashes. It separately checks source
compilation, native recompilation of recovered source, and game recompilation
of recovered source. Crashes/loader errors are not matching compiler rejections.

The shared runner defaults to T7 PC when `--target` is omitted. The older
`verify-t7-game.py` name remains a compatibility entry point.

## Measured results, 2026-12-16

Of 322 inputs (309 generated and 13 focused):

- All **318 accepted** inputs match native compilation byte for byte.
- All **318 canonical chunks** decompile and recompile identically through
  both hvk-tool and the game compiler.
- Three invalid inputs are rejected by both compilers.
- One `hl` case is an explicitly recorded native extension: this x86 game
  rejects it with `60-bit literal not supported without HKS_UI64API`, while
  hvk-tool retains its existing support. Enabled `hi` literals match exactly.

The original scoreboard source also compiles to the exact **37,947-byte**
`scoreboard_target.luac`, SHA-256
`1b003bb3a4ba24ebc3cebfd22b07931f283e7d6df12b54dc2b72aa4a935438da`.
All 1,170 cached shipping T6 PC chunks still pass native decompile/recompile
checks; that corpus measurement is separate from game-compiler execution.

The game oracle exposed the same intermediate modulo precision issue found in
T7: `1 % 1e-30` must fold to zero. The T6 PC path now follows float32
intermediate rounding. Other T6 profiles retain their previous behavior until
verified against their game compilers. Four stress bytecode fingerprints changed
from the older C/patched-DLL baselines; the other 305 remain unchanged. All 309
current stress fingerprints were checked against this game compiler. Nine
focused accepted cases have additional public fingerprints in
[`t6-game-oracle.tsv`](../tests/fixtures/t6-game-oracle.tsv).

The final Windows workspace check passed 217 tests, with 19 unconfigured
private/hardware tests ignored. The separately enabled 1,170-file PC corpus and
309-case stress tests passed. Formatting, normal workspace Clippy and the actual
i686 harness Clippy build pass with warnings denied. The shared runner also
rechecked T7: all 323 accepted cases and both recompilation paths still match.
Local reports are `artifacts/t6/oracle/verification-final/report.json` and
`artifacts/t7/oracle/shared-runner-final/report.json`.

This is finite-suite evidence for one T6 PC multiplayer build. It does not
establish full compiler code coverage or canonical parity for all T6 platforms.
The older C and patched Civ6 DLL evidence remains documented separately.
