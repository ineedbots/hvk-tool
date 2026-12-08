# Native T6 decompiler port

> Paths under `artifacts/` describe local development outputs. They are ignored
> by Git and are not included in release archives; regenerate them using the
> documented tools and your own reference inputs.

Bytecode analysis, a source AST, a Lua writer, straight-line source recovery and
closure/upvalue reconstruction, conditionals and loop recovery are implemented.
The CLI `decompile` command emits source only
after the native compiler reproduces every original byte. Unsupported constructs
or mismatches fail before writing output. No C# engine is invoked at runtime.

[T7 PC](t7-pc.md) now supports target-aware semantic decoding and bounded
control-flow/register-use analysis, including bitwise RK/BK variants and inline
DATA payload validation. Native T7 recovery and recompilation match every byte
for all 3,788 distinct supplied originals across 18 fastfiles, including the
original 2,318-input corpus. The [expanded corpus](../tests/fixtures/t7-pc-fastfiles/README.md)
pins all 8,149 occurrences and accepts no source-recovery failures.

Recovery lives under `src/decompiler/recover/`: the parent module owns shared
state and entry points, with focused modules for blocks/conditionals, loops,
Boolean values, pending expressions/locals, tables, calls/closures and snapshots.
The instruction dispatcher applies shared scope/table preparation, delegates
operation recovery, then handles parallel assignment when appropriate.
Snapshots still clone recoverable state because speculation can rewrite existing
expressions and constraints; rollback preserves work already consumed. This
module split does not claim a reduction in snapshot allocation costs.

```powershell
hvk-tool decompile compiled.lua --chunk-path ui/example.lua -o recovered.lua
```

Pass `--target t6-xbox360` for Xbox 360 bytecode. All 1,033 supplied Xbox 360
chunks pass exact native recovery and independent C recompilation; see
[Xbox 360 verification](xbox360.md). All 324 supplied PS4 chunks also pass
these checks with `--target t6-ps4`; see
[PS4 verification](ps4.md). The exact gate compares bytes using the input
platform profile. PS3 is selected with `--target t6-ps3`; all 1,033 supplied
chunks pass exact recovery and C recompilation. See [PS3 verification](ps3.md).
Wii U uses `--target t6-wiiu`; all 1,129 supplied chunks pass the same checks.
See [Wii U verification](wiiu.md). PC x64 uses `--target t6-pc64`; all 1,169
supplied Microsoft Store chunks pass these checks too. See [PC64 verification](pc64.md).

The original logical chunk path remains required and must reproduce the main
function hash. A hash alone cannot uniquely recover the original path.

## Source reconstruction coverage

Pending register values are folded into expressions or promoted to local
declarations. Implemented cases include literals, globals, field/index reads and
stores, arithmetic/unary/concat expressions, calls/methods, tail calls, varargs,
fixed multiple-result local groups and table constructors with record/list
items. List batches, open trailing call items and constant pools beyond 255 are
covered by exact native roundtrip tests. The current recovery heuristics are
partial; successful output always passes the complete bytecode comparison.

Functions share stable local identities for captures of parameters, enclosing
locals and upvalues. Recovery handles nested/anonymous functions, recursive local
functions, global/field function declarations, methods, captured-variable writes
and captured-local scopes with register reuse. Function-name constraints are
solved together after reconstruction. Generated names are valid aliases chosen
to reproduce hashes; they are not claimed original local names. Fixed global
targets and method `self` names remain fixed. Name hashing respects the compiler's
511-byte truncation, and conflicting constraints or exhausted search fail explicitly.

Recovery supports forward if/else, nested conditionals, comparisons, mixed
conjunction/disjunction conditions, short-circuit values and comparison-result
materialization, numeric for loops and generic iterator loops. Loop recovery supports
custom numeric steps, iterator call result adjustment, nested loops, breaks and
captured loop variables. Matching loop endpoints and register bases are checked.
Backward jumps now recover while/repeat loops, including nested loops, empty or
infinite loops, captured locals, conjunction conditions and threaded break exits.
Jump-chain traversal, condition expressions and structured nesting are bounded.
Threaded conditional exits can share the enclosing branch's escape jump.
Consecutive stores from a fixed-result call recover multiple assignment
to locals, globals, upvalues, fields and indexed targets. Speculative Boolean parsing restores locals, pending values,
tables, declarations and closure/hash metadata on failure; work is never refunded.
The parser distinguishes nested condition locals from temporary operands.
Short-circuit recovery supports existing-local destinations, self references
such as `x = a and x`, and folded constant operands such as `a and true or b`.
Pending operand locals below a value's destination are declared before parsing
the value. Boolean value leaves can jump over their false/true labels.
Loop headers stop statement-condition scanning; closing backward loop jumps
remain inside an `if` body instead of being mistaken for an else escape.
Shared break and loop-back exits are normalized at branch boundaries. Boolean
value recovery recognizes jumps threaded through the jump after its labels.
Index/address evaluation order and constant-pool insertion order preserve
otherwise single-use locals; branch lookahead uses the enclosing local boundary
when examining code past that branch's end.
Branches share outer variable identities while keeping their local declarations
separate; structured nesting is bounded. The writer preserves Lua
precedence, associativity, single-result parentheses, byte strings and float32
literals. Non-ASCII bytes use decimal escapes to avoid UTF-8 re-encoding changes.
NaN constants are rejected because they lack an exact supported literal.

Tests cover 33 core source-recovery cases plus nested/recursive closure, scope,
method and long-name cases under both chunk-path parities; all 256 byte values; 5,000
deterministic float32 patterns plus boundary values, expression grouping and
structured AST emission. Source recovery and writer work/output/depth are
bounded. The CLI test confirms failed exact verification cannot replace an
existing output even with `--force`.

Current game-source coverage is **1,170 of 1,170 chunks** in the supplied full PC
dump. Their original bytes are pinned by SHA-256 in
`tests/fixtures/decompiler-corpus/full-pc-manifest.tsv`; game bytes stay outside Git.
The earlier 369-chunk zombie-mode corpus remains pinned separately in
`tests/fixtures/decompiler-corpus/manifest.tsv`. All 1,170 recovered sources also
reproduce their original targets when compiled
with the C reference compiler, independently of native recompilation.
All 1,170 supplied original chunks pass native source recovery. This is corpus
coverage, not a claim that every possible T6 PC program can be recovered.
Unsupported constructs and exact-verification failures still return errors.
The private 37,947-byte scoreboard target also passes native decompile/compile
and independent C compilation, with SHA-256
`1B003BB3A4BA24EBC3CEBFD22B07931F283E7D6DF12B54DC2B72AA4A935438DA`.
Its recovered source is available locally at `artifacts/scoreboard-native.lua`.
This source coverage is separate from the complete analysis parity below.

Measure coverage without invoking any external compiler or decompiler:

```powershell
cargo run --release --locked --example decompiler_corpus -- `
  C:/path/to/zone_raw `
  artifacts/native-decompiler-corpus.tsv
```

Require the 369 pinned game-source roundtrips in the regression test:

```powershell
$env:HVK_DECOMPILER_GAME_ROOT = 'C:/path/to/zone_raw'
cargo test --release --locked --test decompiler_closures -- --nocapture
```

Require the full PC dump instead (or set both variables to check both corpora):

```powershell
$env:HVK_DECOMPILER_FULL_PC_ROOT = 'C:/path/to/t6-pc-dump'
cargo test --release --locked --test decompiler_closures -- --nocapture
```

The expanded corpus exposed conditional jumps mistaken for else escapes,
constant-false statement branches, threaded `else break` exits, disjunctions in
repeat conditions, existing-local short-circuit assignments and pending locals
read by later Boolean operands. Generated regression cases cover these patterns.
The corpus runner independently recompiles recovered source and compares serialized
output directly with the original file bytes.

## Instruction and register analysis

`decompiler::analyze` creates a separate normalized view of a checked chunk.
It retains raw words/opcodes while folding RK-B, R1 and call/table variants
for analysis. The serialized bytecode model is never normalized or modified.

The analysis includes:

- Register reads/writes, open call/vararg result bases and closure captures.
- Execution successors/predecessors that skip DATA payloads.
- Basic blocks and reachability, including preserved unreachable code.
- Definition use counts over the control-flow graph, with TESTSET edge-specific
  writes, open-result register kills, recursive self captures and loops.

This ports `HksOp.cs` and `DefUse.cs` from the pinned MIT-licensed C# reference
`734d9d857a01b9bcf0999adac637958450e43f67`. Basic blocks and analysis work limits
are additional native infrastructure. Work across a chunk is capped at
32,000,000 analysis steps/register entries; bytecode limits are checked first.
Use counts include unreachable definitions, matching the reference. The open
result base is the reference's instruction-order tracker, not a general-purpose
data-flow solution for arbitrary handcrafted bytecode. Undocumented intrinsic
semantics have not been established by this game corpus.

## Verification

On December 6, 2026, the expanded PC dump passed **1,170/1,170** exact native
decompile/compile comparisons against original file bytes on Windows and static
Linux musl. The full release suites (including private scoreboard), Windows
Clippy and formatting checks passed. Every recovered PC source also compiled
byte-identically with pinned C hksc `afa5ace6b2d11891b094ca637ccc772b9ef4ea59`,
using `-a -c -m32` and the original logical chunk path through
`--file-prefix-map=input.lua=...`. Local evidence is in
`artifacts/full-pc-decompiler-corpus.tsv`, `artifacts/full-pc-c-isolation/summary.txt`
and `artifacts/full-pc-{windows,linux}-tests.log`.

On December 6, 2026, all 369 chunks in the supplied zombie-mode dump matched
the pinned C# engine's normalized words/operands, register reads/writes,
successors, open result bases and use counts: **4,836 functions and 471,034
instruction words**. Native tests separately check block edges, DATA skipping,
unreachable code, loops, register overwrites, TESTSET and recursive captures.
The complete analysis comparison and raw/editable assembly corpus tests passed
on Windows and static Linux musl, along with the full release test suites.

The oracle is exported from Git rather than the potentially modified working
tree. Development tools write only ignored reference sources and snapshots;
they do not modify the game dump or ship in the native executable.

```powershell
./tools/export-decompiler-analysis.ps1 `
  -DumpRoot C:/path/to/zone_raw
$env:HVK_DUMP_ROOT = 'C:/path/to/zone_raw'
$env:HVK_DECOMPILER_ORACLE = (Resolve-Path artifacts/decompiler-oracle).Path
cargo test --release --locked --test decompiler_analysis -- --nocapture
```

With only `HVK_DUMP_ROOT`, the test analyzes every compiled `.lua` file without
comparing a C# trace. Without external inputs, independent generated tests still
run. `HVK_REQUIRE_SCOREBOARD=1` requires the scoreboard analysis fixture.

## Completed recovery work and measured coverage

The generated stress suite now recovers **309/309** inputs exactly, fixing all
65 failures from its initial run. While conditions use Boolean graph reduction
for mixed AND/OR atoms, conditional breaks recover jumps threaded directly to
the loop exit, and overlapping parallel assignments recover compiler snapshot
registers instead of declaring extra source locals. Obsolete while-OR rejection
tests are now positive exact-byte regressions, including nested functions.

The tracked `tests/fixtures/decompiler-stress/manifest.tsv` pins source hashes
and independently matched Rust/C/patched-DLL bytecode hashes. Generate inputs
and enable `HVK_DECOMPILER_STRESS_ROOT` as described in the fixture README;
`HVK_REQUIRE_DECOMPILER_STRESS=1` prevents silently skipping that suite. Every
recovered stress source also reproduces the target through both the patched
DLL and pinned C compiler. Local evidence is in
`artifacts/decompiler-fixed-oracle/`, `artifacts/decompiler-recovered-c-proof/`
and `artifacts/decompiler-fix-{windows,linux}-tests.log`.

The completed 1,623-case matrix (144 goldens + 1,170 game chunks + 309 stress
inputs) also passes patched-DLL and C compilation of every recovered source.
See `artifacts/decompiler-complete-oracle/` and
`artifacts/decompiler-complete-c-proof/`. Final required-fixture release suites
pass on Windows and static Linux musl, with logs in
`artifacts/decompiler-final-{windows,linux}-tests.log`. The final name-search
early-exit change reproduces the identical 1,623 independently verified Lua
sources; `artifacts/decompiler-final-source-parity.json` records their hashes,
the compiler-report hash chain and final executable identities.

All **144/144 C golden chunks** now also recover exactly. The additional fixes
cover TESTSET assignments to existing locals, comparison operand lifetimes and
constant-interning order, table constructors nested in value graphs, ignored
initializer/assignment results, nil padding, mixed table/global/local assignment
targets and multiple-result prefixes. Method-name constraints allow dot/colon
alternatives until a compatible local-table alias is solved. Uncaptured local
scopes, nested repeat scopes, shared while backedges, threaded breaks and
unreachable constant-false blocks preserve their original register and jump
layout. Call/assignment/declaration statements use explicit separators so a
following parenthesized call cannot attach to the preceding line.

The C golden targets are pinned separately in
`tests/fixtures/decompiler-goldens/manifest.tsv`. Set `HVK_GOLDEN_DIR` and
`HVK_REQUIRE_DECOMPILER_GOLDENS=1` to require all 144 recovery checks. Value-graph
recursion and the method-resolution AST walk have explicit nesting bounds in
addition to the shared work budget. No approximate-source fallback was added.

The supplied 1,170-chunk PC corpus is fully recovered. Further work is broader
input coverage, additional loop/Boolean shapes, fuzzing and diagnostics. The
combined corpus results are retained in `artifacts/decompiler-fixes/results.json`.
Reconstruction must preserve evaluation order, grouping, multiple results and
register layout.

The acceptance test is original bytecode -> native Lua decompilation -> native
compilation with the original logical chunk path -> identical original bytes.
Scoreboard and all 1,170 supplied PC game targets now satisfy this test. Analysis
parity alone does not satisfy this acceptance test. Decompiled source must not
contain embedded bytecode or depend on a lookup of existing decompiled sources.

PS5 uses `--target t6-ps5` with the same exact recompilation gate.
See [PS5 verification](ps5.md).
