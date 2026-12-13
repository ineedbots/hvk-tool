# hvk-tool implementation plan

**Historical design document (prepared 2026-12-06).** The Rust implementation now exists and supports T6, T7 and T8 targets. The scope and milestones below record the original plan, not current limitations. See [current status](docs/status.md) and [README](README.md).

Original context: This document is a handoff specification for implementing a new project; it does not claim that the Rust implementation exists yet.

## 1. Objective and scope

Create `hvk-tool`, a native Rust command-line application for Call of Duty: Black Ops II (T6) PC HavokScript. Port the relevant behavior from the C `hksc` compiler and the C# `CoDLuaDecompiler` T6 implementation. Ship one standalone executable per supported operating system, initially Windows x64 and Linux x64.

Required commands:

- Compile Lua source into T6 PC bytecode.
- Decompile T6 PC bytecode into Lua source that recompiles exactly for the supported corpus.
- Disassemble bytecode into a readable, lossless assembly format.
- Assemble that format back into bytecode.

Assembly is included because the user explicitly requested it in the workflow discussion, even though a later scope shorthand listed only compile/decompile/disassemble. Keep it in the implementation unless the user explicitly removes it.

Production must not invoke, embed, dynamically load, or require the C compiler, C# implementation, .NET runtime, Python, or external helper executables. Development and differential testing may use the reference tools. Rust dependencies must not secretly introduce native C/C++ build requirements or runtime helpers.

Out of scope for v1: Xbox 360, PS3, other CoD games, T7, generic Lua VM execution, game memory export, asset extraction, FastFile packaging, a GUI, and a wholesale port of unrelated upstream functionality. Design byte order and word size as explicit profile properties so console support can be added later; reject unsupported profiles rather than approximating them.

## 2. Local reference inventory

The working directory supplied for this conversation is the **C** project. The C# project was discovered in the sibling directory below, rather than inside `hksc`.

| Reference | Local location | Revision inspected |
| --- | --- | --- |
| C compiler | `../hksc` | `afa5ace6b2d11891b094ca637ccc772b9ef4ea59` |
| C# decompiler | `../CoDLuaDecompiler` | `734d9d857a01b9bcf0999adac637958450e43f67`, branch `t6-fix` |
| Proposed new repository | `.` | Create during implementation |

Upstreams:

- C: <https://github.com/Jake-NotTheMuss/hksc>
- C# T6 branch: <https://github.com/Zi0MIX/CoDLuaDecompiler/tree/t6-fix>

The C# checkout has an existing tracked modification in `CoDLuaDecompiler.Decompiler/InstructionConverters/HavokInstructionConverter.cs`: a SETLIST placeholder comment was added in the legacy converter. There are also untracked `Backup/` and `UpgradeLog.htm` entries. Preserve these. Pin reference tests to a clean isolated checkout of the recorded commit, or record the exact patch if testing the modified tree. The dedicated T6 implementation is in `CoDLuaDecompiler.Decompiler/Hks`, rather than the legacy converter.

Before implementing: read applicable `AGENTS.md` instructions in the new repository and its ancestors, confirm reference revisions, and inspect working-tree changes. Do not reset or clean either existing checkout. Use separate build/output directories and never overwrite the target fixture.

## 3. Established scoreboard baseline

Files currently available:

| Artifact | Path relative to the C repository |
| --- | --- |
| Original compiled target, source of truth | `build/windows/scoreboard_target.luac` |
| Supplied decompiled source | `build/windows/scoreboard.lua` |
| Verified C-compiled output | `build/windows/scoreboard_output.luac` |
| C executable | `build/windows/hksc.exe` |

Target length: **37,947 bytes**.

Target SHA-256:

```text
1B003BB3A4BA24EBC3CEBFD22B07931F283E7D6DF12B54DC2B72AA4A935438DA
```

Supplied source SHA-256 at plan creation:

```text
D1E27B1AC919CF7850628BF9D4B23932D08FEFA67BCF04BD2D73C544E5EE3A6A
```

Logical chunk path: **`ui_mp/t6/hud/scoreboard.lua`**.

Reference C build configuration:

```sh
../../configure --release --game=t6 --with-decompiler --multi-plat --uname=Windows_NT
```

The C decompiler was enabled at the user's request, but crashes with an access violation on the smoke test and scoreboard. **Do not port or use the C decompiler as the reference.** Use the dedicated C# T6 implementation. The C compiler remains a working reference.

From `hksc/build/windows`, the exact compilation command proven in this session is:

```powershell
.\hksc.exe -a -c -m32 `
  --file-prefix-map=scoreboard.lua=ui_mp/t6/hud/scoreboard.lua `
  -o scoreboard_output.luac scoreboard.lua
```

The target and this output have identical SHA-256 hashes and byte contents. Without `-m32`, the x64-hosted compiler generated a larger chunk with 64-bit addresses. With `-m32` but without the logical chunk path, the file length matched but **111 bytes differed**, attributable to function hashes in this case. These are concrete regression cases for the Rust implementation.

Observed target header prefix:

```text
1B 4C 75 61 51 0D 01 04 04 04 04 00 00 00
```

This is one independently confirmed compilation round trip. The C# branch README reports exact round trips for all 1,169 vanilla T6 LUI chunks; that broader claim must be reproduced before hvk-tool claims equivalent coverage. This session did not independently regenerate the supplied source with the C# tool.

## 4. Compatibility contract

Separate three acceptance claims:

1. **Container fidelity:** reading and writing a supported original chunk changes no byte.
2. **Assembly fidelity:** disassembly followed by assembly changes no byte.
3. **Source fidelity:** compilation of the supplied matching source, and compilation of Rust-decompiled source, produces the original bytes with the correct chunk path.

Semantic similarity, matching instruction counts, or matching a normalized disassembly is insufficient for these claims. Do not replace freshly generated output with the target, patch output bytes from a fixture, or special-case scoreboard. General behavior must explain every matching byte.

The initial profile is T6 PC, little endian, 32-bit integer/address fields, 32-bit instructions and float32 numbers. The executable's host architecture must never change the bytecode profile. Default compilation produces the stripped T6 layout demonstrated by the fixture. Initially reject unsupported debug layouts with a precise error; additional layouts require their own tests.

Use explicit-width integer arithmetic and wrapping operations where reference behavior wraps. Preserve raw float32 bit patterns, signed zero, string bytes, constant ordering, child-prototype ordering, hashes and all serialized metadata. Handle non-finite numbers without silently canonicalizing them. If a bytecode constant cannot be represented faithfully in supported Lua syntax, report an exact-decompilation limitation; lossless assembly must still preserve it.

Treat chunk paths as logical game paths, separate from disk paths. Convert input separators to `/` for the logical path; preserve case and do not resolve against the current working directory, lowercase, or otherwise rewrite identity bytes. Prefix the logical path with `@` internally exactly once.

T6 function hash behavior from both references:

- Start with `5381` as a wrapping `u32`.
- Concatenate source identity and the function name when one exists.
- Hash every second byte of that concatenation, starting at offset zero.
- Each step computes `h * 33 + signed_byte`, wrapping modulo 2^32.
- The main function name is `(main chunk)`; anonymous functions use the reference's null/name rules.
- Do not reset the every-second-byte parity at the source/name boundary.

C# uses Latin-1 bytes and signed-byte contributions. Confirm non-ASCII behavior against the pinned C build before claiming support for non-ASCII chunk identities. Initially accept ASCII logical paths and emit a clear unsupported-path error for other identities rather than inventing UTF-8 hashing behavior. Lua string contents still require arbitrary byte support.

## 5. CLI specification

```text
hvk-tool compile <source.lua> --chunk-path <game/path.lua> -o <output.luac>
hvk-tool decompile <input.luac> --chunk-path <game/path.lua> -o <output.lua>
hvk-tool disassemble <input.luac> -o <output.hvka>
hvk-tool assemble <input.hvka> -o <output.luac>
```

Use `--target t6-pc` with `t6-pc` as the default. Include standard `--help` and `--version`. Do not add other game targets until implemented and tested. A public verification command is optional after v1; a complete internal verification harness is mandatory.

Require `--chunk-path` for source compilation and exact source decompilation in v1. An isolated `scoreboard.luac` does not encode a uniquely recoverable original path; function hashes are lossy. The C# suffix-matching recovery is a useful later convenience, not proof that the path is recoverable. Future `--root` support may derive a logical path explicitly. Assembly already carries hashes and should not recompute them.

Diagnostics go to stderr; successful output goes to the requested file. Emit errors with disk path, byte offset/function/instruction for binary problems, and line/column for source/assembly problems. Exit codes: 0 success, 1 processing/compatibility failure, 2 usage error. Do not report success after incomplete decompilation. Preserve useful warnings and make exactness-affecting unsupported constructs fail explicitly.

Reject input/output referring to the same file. Refuse overwriting existing output unless `--force` is supplied. Write to a temporary file in the output directory and replace the destination only after success. Define and test replacement behavior on both operating systems. Do not leave apparently successful partial Lua files after errors.

## 6. Repository and architecture

Start with a single Cargo package containing a reusable library and thin binary; avoid a large workspace until needed. Suggested layout:

```text
hvk-tool/
  Cargo.toml
  Cargo.lock
  rust-toolchain.toml
  src/
    main.rs                  # CLI parsing, I/O and exit codes
    lib.rs                   # public operations and options
    error.rs
    profile.rs
    bytecode/{mod,reader,writer,model,opcode,validate}.rs
    hash.rs
    assembly/{mod,lexer,parser,writer}.rs
    compiler/{mod,lexer,parser,codegen,registers,constants}.rs
    decompiler/{mod,ast,context,def_use,function,control,exec,names,writer}.rs
  tests/
    scoreboard_e2e.rs
    bytecode_roundtrip.rs
    assembly_roundtrip.rs
    compiler_cases.rs
    decompiler_cases.rs
    malformed_inputs.rs
    fixtures/scoreboard/manifest.json
  tools/                     # development-only reference runners
  docs/{bytecode,assembly,compatibility,porting}.md
  THIRD_PARTY_NOTICES
  LICENSE
  .github/workflows/ci.yml
```

Use a pinned stable Rust toolchain chosen when implementation begins and commit Cargo.lock. Select a small dependency set: a Rust CLI parser, structured error support if useful, and SHA-256 support in the test harness. Audit dependency features for native build dependencies. Do not use a generic Lua parser/code generator unless it demonstrably preserves the required HavokScript behavior; directly porting the reference parser is the safer baseline.

Separate the lossless serialized model from normalized semantic views. A prototype retains exact raw instruction words, typed constants with raw payloads, flags, hash presence/value and children. The container retains header fields, type table entries, alignment bytes and supported metadata. Decoding opcodes into normalized operations must not erase BK, R1, specialized CALL/TAILCALL or table-access variants needed by assembly and serialization.

Avoid an opaque whole-file blob masquerading as a reader/writer. Parse all supported fields, preserve explicit raw padding where needed, and validate length/count relationships. Reject unexplained trailing bytes in v1. Identify offsets and field widths from `ldump.c`/`lundump.c`; the simplified C# reader skips data that a lossless implementation must retain.

## 7. Reference porting map

### C compiler

Within `hksc/src`, use:

- `hkscconf.h.in`, `hkscluaconf.h`, generated configuration: exact feature gates for T6, distinct from T7/IW6/FromSoftware.
- `llex.c`, `lparser.c`: tokenization, grammar, scope, function naming and source semantics.
- `lcode.c`, `lopcodes.h`, `lopcodes.c`: expression lowering, register allocation, opcode selection, jumps, constant folding and instruction encoding.
- `lobject.c`, `lstring.c`, `lfunc.c`: numeric parsing, string/constant behavior and function hashes.
- `ldump.c`, `lundump.c`: authoritative serialization and loading rules.
- `hksclib.c`, `lobject.c`: default settings and chunk-path identity handling.
- `lprint.c`, `lprintk.c`: readable instruction semantics; current listings are diagnostic output, not a lossless assembly grammar.
- Existing `test/` and `test/error/`: mine representative valid and invalid compiler cases, preserving their license notices.

Port behavior in small sections with differential tests. Keep an explicit mapping from reference functions to Rust modules in `docs/porting.md`. Reproduce scope/register choices, evaluation order, numeric folding and instruction ordering before attempting refactoring or extra optimizations. Float parsing/folding and platform-dependent math calls require special attention for Windows/Linux parity.

### C# dedicated T6 decompiler

Within `CoDLuaDecompiler/CoDLuaDecompiler.Decompiler/Hks`:

| Reference file | Rust responsibility |
| --- | --- |
| `HksChunk.cs` | Serialized prototype/constant interpretation and hash semantics; supplement its skipped fields from C |
| `HksOp.cs` | Raw and normalized instruction decoding |
| `Ast.cs`, `Ctx.cs` | AST, local variables, context and name constraints |
| `DefUse.cs` | Definition/use analysis |
| `FunctionDecompiler.cs` | Function reconstruction and register/local reasoning |
| `FunctionDecompiler.Control.cs` | Branches, loops and structured control flow |
| `FunctionDecompiler.Exec.cs` | Symbolic instruction handling |
| `T6Decompiler.cs` | Entry flow, chunk identity and name-hash constraint solving |
| `LuaWriter.cs` | Lua emission, parentheses, strings, numbers and declaration order |

Port the dedicated implementation, including name solving and warnings, rather than replacing it with the legacy generic SSA converter. Preserve multi-return semantics, open calls/varargs, closure captures, table construction, branch structure, shadowing and declaration placement. These can change recompiled bytecode even when emitted source behaves similarly.

The name solver deliberately chooses identifier collisions to reproduce function hashes. It does not recover original identifier spelling. Port its modulo arithmetic, concatenation parity, suffix constraints, search order and conflict handling. A matching hash alone never proves the function body matches.

Development helpers worth inspecting: `tools/roundtrip.py`, `tools/classify.py`, and their `hksbc` parsing/comparison helper. The existing roundtrip script invokes hksc without `-m32`, so adapt the harness or build the reference with the correct target; do not copy that invocation blindly on an x64 host.

## 8. Bytecode and instruction implementation requirements

Write `docs/bytecode.md` from the pinned sources before implementing the complete reader. Cover header fields, the type table, byte offsets, endian rules, sizes, string lengths/terminators, absolute-position alignment, constant tags, function metadata/hash markers, children and supported stripping/debug states. Verify the document against scoreboard and generated microfixtures.

Confirmed instruction layout from the dedicated T6 decoder:

- Opcode: bits 25..31 (7 bits).
- A: bits 0..7 (8 bits).
- C: bits 8..16 (9 bits).
- B: bits 17..24 (8 bits), with the additional RK-B flag encoded by relevant BK opcode variants.
- Bx: bits 8..24 (17 bits).
- sBx: Bx minus `0xFFFF`.

Use opcode-specific operand schemas; not every instruction is ABC and not every B/C value is an RK operand. Validate jump bases, closure capture pseudo-instructions and SETLIST payload words from the references. Keep raw words available for DATA/payload entries and opaque instruction preservation. Reject unsupported executable operations during decompilation rather than silently treating them as another opcode.

Readers must check bounds before allocation and reads; reject negative counts, overflow, truncation, invalid references and unsupported headers. Enforce documented configurable/internal resource limits for chunk size, prototype depth, total instructions, strings and name-solving work. Return errors instead of panics or unbounded allocations.

## 9. Lossless assembly specification

Create a versioned UTF-8 textual format, `.hvka`, documented before treating it as stable. It must represent every supported serialized field without relying on external sidecars or the original file. Suggested directives include a format version, target/header, ordered type entries, prototype sections, parameter/upvalue/vararg/stack metadata, hash presence/value, ordered constants, alignment bytes and instruction entries.

Use symbolic jump labels and explicit registers/constants/prototype references. Preserve raw opcode variants. Float constants must support raw 32-bit hexadecimal bits; strings must support reversible byte escapes, embedded NUL and non-UTF-8 bytes. Keep original constant indices, including duplicates; never deduplicate automatically. Include an explicit raw-word instruction form for payload words and exact encodings. Raw words supplement normal readable mnemonics, rather than making the entire disassembly an uninterpreted hex dump.

Assembly should be deterministic: identical input yields identical text on Windows/Linux, using LF endings and no memory addresses, timestamps or local disk paths. Parsing should allow comments and harmless whitespace changes. Reject duplicate/undefined labels, out-of-range operands, invalid referenced indices and fields inconsistent with the selected profile. Use a sizing/layout pass before final serialization because absolute alignment and variable-length fields affect offsets.

## 10. Implementation milestones and completion gates

### M0 — Scaffold and preserve the oracle

- Create the new sibling repository and Cargo package, notices, toolchain pin, architecture docs and Windows/Linux CI.
- Record reference URLs, commits, config and dirty-tree caveat in a provenance manifest.
- Copy fixtures byte-for-byte into a local test fixture directory, or import them with a development command. Record hashes, length and logical path; verify fixture hashes before tests.
- Rerun the proven C compilation and compare bytes to establish an unchanged baseline.
- Build/run the pinned C# T6 decompiler against the target with the logical path preserved in its input tree. Compile its fresh output with C and compare it to the target. This closes the current decompilation provenance gap.

Gate: known-good baseline recorded, fixture immutable, minimal native Rust CLI builds on both operating systems. No claim of a complete engine yet.

### M1 — Lossless binary core

- Implement the profile, hash function, raw constants/prototypes, opcode table, checked reader/writer and validators.
- Add fixtures for each supported constant type, nested functions, flags and alignment cases.
- Build an internal structural comparator that reports the first differing serialized field, function path and instruction, plus raw byte offset.

Gate: `write(read(scoreboard_target))` is identical to the target; opcode encode/decode preserves all valid tested operand boundaries; malformed inputs return bounded errors.

### M2 — Disassemble and assemble

- Finalize assembly v1, implement parser/printer, labels, raw variants, constants and metadata.
- Implement CLI commands with safe output handling.

Gate: target -> assembly -> bytecode is exactly identical. Add independent hand-authored assembly examples and edited-label/constant cases so tests do not merely confirm mutually compatible bugs.

### M3 — Compiler

- Port lexer/numeric literals and parser/scoping first, then code generation, register allocation, constants, closures, control flow and hashes.
- Add progressively larger differential cases against C, including invalid input diagnostics, table literals, precedence, short circuit expressions, loops, varargs and multiple returns.
- Keep T6 extensions and opcode specialization faithful; do not import T7 behavior through shared reference branches.

Gate: compiling the supplied scoreboard source with its logical path produces exactly the immutable target. Require both platforms to produce the same bytes. Passing this does not yet prove the Rust decompiler.

### M4 — Decompiler

- Port the dedicated C# modules in dependency order: model/AST/context, opcode semantics, def-use, instruction execution, structured control flow, source writer and name solver.
- Differential-test function-level and small-script cases against the pinned C# engine and both compilers.
- Emit explicit errors for constructs outside supported exact reconstruction; retain internal diagnostics identifying the function/PC.

Gate: target -> Rust decompiled source -> Rust compiler -> bytecode is exactly identical to target on both platforms. Also run both cross-reference paths in section 11 to avoid compiler/decompiler bugs canceling each other.

### M5 — Coverage, robustness and release

- Expand to an available local vanilla T6 corpus and record exact successes/failures by revision and chunk path. Do not claim 1,169/1,169 from the upstream README without rerunning it.
- Add fuzz/property tests for binary and assembly parsing plus targeted compiler/decompiler regressions; turn every discovered bug into a small fixture where possible.
- Finish CLI help, installation/build instructions, supported-profile documentation and compatibility limitations.
- Produce Windows/Linux release executables, checksums and notices; test execution without the reference tools installed.

Gate: all mandatory scoreboard tests and supported-corpus tests pass; clean build/format/lint/test checks; release executables perform all four operations without runtime helpers.

## 11. Verification matrix

Tests must compare complete byte slices. SHA-256 verifies fixture identity and reports results; it does not replace actionable byte/field comparisons.

| Test | Required result |
| --- | --- |
| Fixture integrity | Original length/hash match the manifest before processing |
| Binary read/write | Rust read -> Rust write equals target |
| Assembly round trip | Rust disassemble -> Rust assemble equals target |
| Existing source compilation | Supplied `scoreboard.lua` -> Rust compile equals target |
| Complete native round trip | Target -> Rust decompile -> Rust compile equals target |
| Decompiler isolation | Target -> Rust decompile -> pinned C compile equals target |
| Compiler isolation | Target -> pinned C# decompile -> Rust compile equals target |
| Reference baseline | Supplied source -> pinned C compile equals target |
| Platform parity | Windows and Linux produce identical binary outputs and deterministic assembly |
| Negative inputs | Invalid binary/source/assembly returns errors without crashes or final partial output |

The independent cross-reference tests are development/CI integration tests gated on explicit reference executable locations. Native library/CLI tests must not need C, .NET or Python. Make missing scoreboard fixture a hard failure in the required private E2E job; do not silently skip it. Public CI may run a separately labeled generated-fixture suite if original game assets are not distributable there.

Example final CLI acceptance sequence:

```text
hvk-tool compile tests/fixtures/scoreboard/scoreboard.lua --chunk-path ui_mp/t6/hud/scoreboard.lua -o WORK/from-source.luac
hvk-tool disassemble tests/fixtures/scoreboard/scoreboard_target.luac -o WORK/scoreboard.hvka
hvk-tool assemble WORK/scoreboard.hvka -o WORK/from-assembly.luac
hvk-tool decompile tests/fixtures/scoreboard/scoreboard_target.luac --chunk-path ui_mp/t6/hud/scoreboard.lua -o WORK/decompiled.lua
hvk-tool compile WORK/decompiled.lua --chunk-path ui_mp/t6/hud/scoreboard.lua -o WORK/from-decompiled.luac
```

Use a fresh temporary `WORK` directory. All three generated `.luac` files must match the target's length and every byte. The test harness must run the executables, check exit codes and compare files; documenting commands alone is not an E2E test.

Source text need not match the supplied decompilation, since valid hash-collision names and formatting can differ. Persist source and assembly artifacts on failed tests for diagnosis. Classify mismatches as header/profile, layout, instructions, constants, metadata/hashes or trailing data, including the earliest differing byte and prototype path.

## 12. Portability, release and provenance

Build separate artifacts for Windows x64 and Linux x64. Prefer a musl Linux target for portability if the chosen pure Rust dependencies support it; validate the binary on a clean Linux environment. On Windows, verify runtime dependencies and choose static runtime linkage where needed to meet standalone distribution. A single binary per platform does not mean the same executable file runs on both operating systems.

Run format checks, clippy with an agreed warning policy, unit/integration tests and release-mode E2E tests in Windows/Linux CI. Pin exact tool versions when configuring CI; dependency/toolchain updates must rerun the byte-equivalence gates. Do not promise release binary reproducibility unless explicitly tested; deterministic generated bytecode is mandatory.

Both references contain MIT-style licenses. Preserve the exact relevant copyright/license texts and attribution for ported portions, including Lua/hksc and CoDLuaDecompiler/katalash notices. Choose the new project's license consistently with those obligations and record provenance per module. The game's compiled/source fixtures are separate assets: keep them local/private until their redistribution status is established; do not assume MIT licensing of the tools licenses game content.

## 13. Decisions and pitfalls for the implementer

- Implement native Rust engines, not a subprocess wrapper or FFI bridge.
- Start a new repository; keep existing reference trees intact.
- Default to T6 PC 32-bit serialization even on a 64-bit host.
- Preserve original opcode variants and raw data alongside normalized semantics.
- Make logical chunk identity explicit; hashes cannot uniquely recover a path.
- Do not canonicalize constants, rename locals freely, reorder expressions or optimize code before exactness is demonstrated.
- Port floating-point and integer edge behavior deliberately, especially host C differences and signed-byte hash arithmetic.
- Treat the scoreboard target as immutable. A regenerated target is not a fix for a failing test.
- Report exactness limits honestly. A readable Lua listing is not evidence of exact recompilation.
- Keep milestones reviewable and independently tested; implement the binary foundation before tackling the largest compiler/decompiler ports.

The initial implementation task is M0, followed by M1. Completion of the whole project means all four native commands ship and the mandatory scoreboard verification matrix passes on Windows and Linux.
