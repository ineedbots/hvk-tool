# T7 dedicated-server compiler oracle

`t7-game-compiler` is a Windows x64 development executable that invokes the
HavokScript compiler and serializer statically linked into one locally supplied
Black Ops III unranked dedicated-server memory dump. The portable hvk-tool does
not load game code. No game image, DLL or decompiled game code is distributed.

## Build and invoke

```powershell
cargo build --locked --release --workspace
target/release/t7-game-compiler.exe C:/local/BlackOps3_UnrankedDedicatedServer_dump.exe input.lua output.luac ui/test.lua
```

The positional arguments are the verified executable dump, source file, new
output file, and logical chunk path without `@`. The harness adds `@` itself.
The adjacent `steam_api64.dll` and other imported system libraries must be
available. Existing output files are protected. Source is limited to 64 MiB;
serialized output is limited to 256 MiB. Compiled Lua is never executed.
`--integer-literals` enables both hi/hl extensions. `--debug` selects stripping
level 0 instead of the default level 2. Exact comparisons below use level 2.

Only this pinned image is accepted (SHA-256):

```text
5a91e885976e30d2cc328c966e5f7fe6e545317a19187ed32b3c03c054f9c0e3
```

This is an unpacked memory dump, not the smaller original Steam executable.
Another build or a newly captured dump needs independent analysis and a new
profile; changing the hash check alone is insufficient.

## Invocation and ABI

The harness maps the verified PE sections at their preferred base
`0x140000000`, rebinds all imports, applies the original section protections,
and registers the image's unwind table. It does not call the process entry
point, game initialization, Steam APIs or TLS callbacks. Merely loading imported
DLLs does run their ordinary loader initialization. A separate process handles
each input; Windows reclaims the VM, image and CRT/FLS resources on exit.
This implementation is deliberately unsuitable as a reusable in-process library.

The snapshot contains stale process-specific state. Three data values are
reinitialized: CRT process heap (`RVA 0xb3b5ad0`), CRT FLS index (`0x13769ac`),
and multibyte locale pointer (`0x1376c78`, reset to the static C locale at
`0x1376d80`). The state allocator callback uses the host Windows heap, whose
x64 allocations meet the VM's 16-byte alignment requirement. All other reserved
settings retain constructor defaults. Compiler options disable structures and
bytecode sharing; serialization uses little endian. The compiler and serializer
instructions are unchanged. No disk image or running game is patched.

IDA analysis of the supplied dedicated-server IDB established these RVAs:

| RVA | Role |
| --- | --- |
| `0x3e2300` | State-settings constructor |
| `0x3f3270` | New-state wrapper; calls `0x3f4da0` |
| `0x3f48d0` | `hksL_loadbuffer` |
| `0x3f4990` | `hks_dump` |
| `0x3f4210` | Stack-value string conversion for diagnostics |
| `0x3e7710` | Arithmetic constant folding, analyzed for modulo precision |

State settings occupy 152 bytes; the compiler settings at offset 80 occupy
32 bytes. Within compiler settings, sharing is at 16, integer literal options
at 20, and debug-map callback at 24. State sharing and dump endianness are at
136 and 140. Compile-time assertions protect these offsets. The BOIII headers
and standalone Civ6 DLL use different layouts and must not be substituted.
BOIII supplied useful initial function addresses; the harness does not depend
on building or modifying BOIII.

## Differential verification

Generate the existing deterministic stress sources, then run:

```powershell
python tools/generate-havok-stress.py --output artifacts/t7-stress
python tools/verify-t7-game.py --image C:/local/BlackOps3_UnrankedDedicatedServer_dump.exe --stress artifacts/t7-stress --output artifacts/t7-game-verification
```

The report directory must be new. `--jobs` defaults to 4 (range 1–16).
`--oracle` and `--native` override the executable paths. Each subprocess has a
30-second timeout. Raw canonical/native chunks, recovered source, recompilation
outputs, diagnostics, source hashes and case results are preserved. The JSON
report records image hashes before/after, executable hashes, runner hash,
target identity, elapsed time and separate compilation/recovery counts.
Crashes and loader errors never count as matching syntax rejections.

`tools/verify-game-compiler.py` is the shared T6/T7/T8 runner; the command above
retains its original T7 compatibility entry point. The runner checks canonical compilation against native compilation, decompiles
the canonical output, and recompiles that source through both compilers. It
includes T7 shifts/bitwise operations, precedence, conversion boundaries,
require calls through globals/fields/locals, nested function names, hi/hl
literals, modulo rounding, and invalid syntax, in addition to the 309 generated
cases. It never executes the input Lua.

Public authored-source fingerprints in
[`t7-oracle.tsv`](../tests/fixtures/t7-oracle.tsv) run in ordinary Cargo tests.
They cover the focused accepted cases, including four minimized modulo
regressions. Their expected hashes come from this game compiler, independently
of hvk-tool's output.

## Measured results, 2026-12-16

The final run checked 326 inputs: 309 generated stress cases and 17 focused
cases. All 323 accepted inputs matched native compilation byte for byte.
All 323 canonical chunks decompiled successfully; recompiling the recovered
source through both hvk-tool and the game compiler reproduced the original
canonical bytes. Both compilers rejected the three invalid inputs. The game
image's SHA-256 was unchanged after the run.

The first run exposed four source-compilation mismatches sharing one cause:
modulo folding retained double precision for the product before subtraction.
For example, `1 % 1e-30` emitted a small negative constant instead of zero.
The T7 path now follows the game's float32 intermediate operations. Subsequent
[T6 PC game-linked verification](t6-game-oracle.md) established the same rule
for that profile. [T8 PC](t8-game-oracle.md) now has the same independent check;
other T6 profiles and T8 PS4 retain their earlier behavior. The four
minimized cases are included in the public fingerprints.

The Windows workspace suite passed 216 tests (19 unconfigured private/hardware
tests ignored), plus formatting and Clippy with warnings denied. The local full
report is `artifacts/t7/oracle/verification3/report.json`; the game-linked
suite is separate from existing shipping-corpus roundtrip measurements.

This evidence applies to this T7 PC dedicated-server build. It does not certify
all client builds, PS4, T6 or T8. A finite input suite is not complete compiler
code coverage; measured block coverage and broader generated cases remain
follow-up work under issue #22.
