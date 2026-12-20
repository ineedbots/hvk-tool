# T8 PC shipping compiler oracle

`t8-game-compiler.exe` invokes the statically linked HavokScript compiler and
serializer from the supplied unpacked BO4 PC image. It is a Windows x64
development executable; the portable hvk-tool CLI does not load game code.

## Build and invoke

```powershell
cargo build --locked --release -p hvk-dev-tools --bin t8-game-compiler
target/release/t8-game-compiler.exe 'C:/local/t8-pc-unpacked.exe' input.lua output.luac ui/test.lua
```

Arguments are the pinned unpacked dump, source, new output, and logical chunk
path without `@`. Output must not exist. `--integer-literals` enables compiler
integer options; this build supports `hi` but rejects `hl` despite its x64 ABI.
`--debug` selects strip level 0; the default is strip-all level 2. Source/output
limits are 64/256 MiB. The compiled Lua is never executed.

The supplied `BlackOps4 - Copy.exe` has encrypted compiler code on disk. The
dump contains its unpacked code; mapping the original encrypted bytes would
not invoke that compiler. The supplied Shield proxy was inspected to establish
the post-unpack/plugin lifecycle and distinguish its runtime patches. The
isolated oracle does not require building Shield or starting the game.

| Local image | SHA-256 |
| --- | --- |
| Original `BlackOps4 - Copy.exe` | `094a42e0bb93f52eaec8d293da0995302a0c34b958bca5353d73d0e77d0b1bdb` |
| Accepted `t8-pc-unpacked.exe` | `03149419d0775a904109923af87e01b1c5173d34681fba293682ad81eb6867db` |

Both supplied PE headers have x64 machine type and timestamp `0x63f68f92`.
Only the pinned unpacked image is accepted. A different dump can have different
snapshot addresses, initialization state and existing hooks even if it came
from the same original executable; it needs a separate verified profile.
Proprietary executables, DLLs and disassembly stay local.

## Invocation and process setup

The mapper reserves the dump at base `0x7ff7b2e40000` (image size `0x14079000`),
copies its sections, resolves imports, restores section protections, registers
the image unwind table and flushes the instruction cache. No process entry
point or game TLS callback is invoked. Each invocation creates a fresh VM;
Windows reclaims the image and VM resources on process exit. This is a CLI
oracle, not a reusable in-process library. The x64 MSVC harness is linked at
`0x140000000` without randomized EXE placement so its own image cannot overlap
the pinned dump range. Other occupied mappings still produce an explicit error.

System DLLs are loaded with `LOAD_LIBRARY_SEARCH_SYSTEM32`. In particular, this
avoids loading the installed `XInput9_1_0.dll` Shield proxy into the harness.
Imports from Oodle, Bink, REV.Runtime and Vivox point to a terminating diagnostic
instead of initializing game services. An unexpected call fails; no service
initialization is simulated. The compiler path used by the measured suite does
not call those imports.

The snapshot's process-specific CRT data must be recreated:

| RVA | Reinitialization |
| --- | --- |
| `0x12d576c8` | CRT process heap handle |
| `0x5a869e0` | Fresh CRT FLS slot with no snapshot callback |
| `0x12d56fa8` | Current locale pointer reset to static C locale at `0x5a869f0` |
| `0x12d57480 + 5*8`, `+6*8` | Rebound encoded allocator-CRT `FlsGetValue`/`FlsSetValue` entries |
| `0x12d56ac0 + 2*8`, `+3*8` | Rebound encoded exception-CRT `FlsGetValue`/`FlsSetValue` entries |

The encoded entries retain the snapshot cookie at `0x5a864e8` and use its
rotation/XOR scheme. Both linked CRT copies need fresh FLS function pointers.
The second copy is used during exception/longjmp cleanup; leaving its captured
pointers intact caused recursive access violations that ended as a stack overflow
once the system DLL addresses changed. This is bootstrap data repair, with no
compiler instruction changes. The VM allocator uses zero-initialized Windows x64 heap
storage, preserving 16-byte alignment and old contents on reallocation. Zeroing
is needed because the game's first allocation-profiler callback reads the
new state's context before the state initializer clears it. Without this,
recycled host storage caused nondeterministic bootstrap faults. These are data
and allocator setup changes; the harness installs no compiler or serializer
instruction patches. The dump already contains unrelated proxy hooks; those
runtime APIs are outside the invoked compiler path.

The differential runner requires a native CLI that prefixes compiler-phase
failures with `source compilation failed:`. Missing inputs and output publication
errors do not carry this marker and cannot count as shared syntax rejections.
Rebuild the native executable when updating the runner.

## Verified ABI and addresses

| RVA | Role |
| --- | --- |
| `0x3743400` | State-settings constructor |
| `0x3754b10` | New-state wrapper; calls `0x3756720` |
| `0x3756210` | `hksL_loadbuffer` |
| `0x3756370` | `hks_dump` |
| `0x3755730` | Error-string conversion |
| `0x374b7e0` | Bytecode header writer, inspected for format/type table |

State settings are 152 bytes, with 32-byte compiler settings at offset 80.
Integer literal options are at 20 within compiler settings; state sharing and
endianness are at 136/140. Compile-time assertions enforce these layouts.
Structures and sharing are disabled and dumping is little endian. Other
reserved settings retain constructor defaults.

## Reproduce verification

```powershell
cargo build --locked --release
python tools/generate-havok-stress.py --output artifacts/t8-game-stress
python tools/verify-game-compiler.py --target t8-pc --image 'C:/local/t8-pc-unpacked.exe' --hash-map tests/fixtures/t8-oracle-hashes.csv --stress artifacts/t8-game-stress --output artifacts/t8-game-verification
```

Use a new output directory. The runner snapshots the executables there so a
concurrent Cargo relink cannot change tools between cases. Reports retain tool,
image, source and optional mapping hashes, diagnostics, canonical/native bytes,
recovered source and both recompilations. Every subprocess has a 30-second
timeout. Crashes and loader errors never count as matching compiler rejections.

The three-entry public mapping contains known preimages from the authored test
inputs. It lets recovered hash values use canonical quoted syntax. It is
separate from the large game-corpus identifier dictionary. Users can still
compile and decompile through hvk-tool without any mapping.

## Findings and limits

The final run checked **339 inputs**: 309 generated stress sources and 30
focused sources. All **332 accepted inputs** match native compilation byte for
byte. All 332 canonical chunks decompile and recompile identically through
both compilers, using the recorded three-entry mapping for hash values.
Four invalid inputs are rejected by both compilers; three additional inputs
exercise the explicitly recorded hvk-tool extensions below. The pinned dump's
SHA-256 is unchanged after the run.

The native corpus regression gate also passed all 4,793 PC occurrences and
4,436 PS4 file identities (4,087 distinct source roundtrips), with the existing
external function-name dictionary. These corpus checks exercise native codec,
assembly and source recovery; they do not run every corpus file through the
game compiler. Local reports are
`artifacts/t8/oracle/verification-final/report.json`,
`artifacts/t8/oracle/boundary-probes/report.json`, and
`artifacts/t8/oracle/corpus-regression.log`.
The final Windows workspace suite passed 218 tests (19 unconfigured
private/hardware tests ignored); formatting and Clippy passed with warnings denied.

- T8 PC modulo folding rounds intermediate results to float32 before
  subtraction. The native PC profile now matches this; PS4's previous folding
  behavior is retained pending independent platform verification.
- Ordinary quoted sugar following a token named `require` rewrites paths even
  for fields, locals and colon methods. Parenthesized/long-string forms do not
  trigger the same quoted-token rewrite. The focused cases pin this behavior.
- The game accepts `@"text"` as a hash value and `table.@name` as a hashed field.
  A bare `@name` value, numeric `0x...xh` literals and `hl` are hvk-tool
  extensions rejected by this build. They are reported separately, not counted
  as canonical byte-equality successes. Enabled `hi` is independently checked.
- Mapped hash values now decompile as `@"name"`, including within brackets.
  Hashed function/colon identifiers retain their required `@name` syntax.
  Unknown preimages retain raw numeric literals for exact native recompilation;
  canonical recompilation requires known preimages for those values.
- The 255-byte quoted `require` boundary compiles exactly. An optional
  `--boundary-probes` run also tests 256 bytes: the isolated oracle exits with
  `0xc0000409`, while hvk-tool rejects the length cleanly. That run deliberately
  exits unsuccessfully and records the oracle abort. It is not counted as a
  successful syntax-rejection comparison or a valid-input mismatch.

The public accepted-source fingerprints in
[`t8-game-oracle.tsv`](../tests/fixtures/t8-game-oracle.tsv) cover bitwise
operations, precedence, conversions, function names, integer/hash literals,
modulo precision and require forms. They run without private images.

This evidence is specific to one supplied T8 PC snapshot and the measured
inputs. It does not prove complete compiler code coverage or canonical parity
for T8 PS4 or other builds. Corpus roundtrips remain a separate check.
