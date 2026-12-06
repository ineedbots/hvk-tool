# Native T6 decompiler port

Bytecode analysis, a source AST, a Lua writer, straight-line source recovery and
closure/upvalue reconstruction, conditionals and loop recovery are implemented.
The CLI `decompile` command emits source only
after the native compiler reproduces every original byte. Unsupported constructs
or mismatches fail before writing output. No C# engine is invoked at runtime.

```powershell
hvk-tool decompile compiled.lua --chunk-path ui/example.lua -o recovered.lua
```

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

Recovery supports forward if/else, nested conditionals, comparisons and some
conjunctions, numeric for loops and generic iterator loops. Loop recovery supports
custom numeric steps, iterator call result adjustment, nested loops, breaks and
captured loop variables. Matching loop endpoints and register bases are checked.
Backward jumps now recover while/repeat loops, including nested loops, empty or
infinite loops, captured locals, conjunction conditions and threaded break exits.
Jump-chain traversal, condition expressions and structured nesting are bounded.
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

Current game-source coverage is **164 of 369 chunks**, including the previously
supported empty script. These 164 original targets are pinned by SHA-256 in
`tests/fixtures/decompiler-corpus/manifest.tsv`; their game bytes stay outside Git.
All 164 recovered sources also reproduce their original targets when compiled
with the C reference compiler, independently of native recompilation.
The other 205 stop at unsupported control flow, Boolean value materialization or
register/local recovery. No corpus failure reached an approximate-source success.
Scoreboard source recovery is still unfinished.
This source coverage is separate from the complete analysis parity below.

Measure coverage without invoking any external compiler or decompiler:

```powershell
cargo run --release --locked --example decompiler_corpus -- `
  D:/Games/BO2/t6staging/mods/zm_perks/zone_dump/zone_raw `
  artifacts/native-decompiler-corpus.tsv
```

Require the 164 pinned game-source roundtrips in the regression test:

```powershell
$env:HVK_DECOMPILER_GAME_ROOT = 'D:/Games/BO2/t6staging/mods/zm_perks/zone_dump/zone_raw'
cargo test --release --locked --test decompiler_closures -- --nocapture
```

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
  -DumpRoot D:/Games/BO2/t6staging/mods/zm_perks/zone_dump/zone_raw
$env:HVK_DUMP_ROOT = 'D:/Games/BO2/t6staging/mods/zm_perks/zone_dump/zone_raw'
$env:HVK_DECOMPILER_ORACLE = (Resolve-Path artifacts/decompiler-oracle).Path
cargo test --release --locked --test decompiler_analysis -- --nocapture
```

With only `HVK_DUMP_ROOT`, the test analyzes every compiled `.lua` file without
comparing a C# trace. Without external inputs, independent generated tests still
run. `HVK_REQUIRE_SCOREBOARD=1` requires the scoreboard analysis fixture.

## Remaining port

Next are broader Boolean condition/value recovery, including disjunctions and
comparison-result materialization, in
`FunctionDecompiler.Control.cs` and broader local,
scope and multiple-assignment recovery. Reconstruction must preserve evaluation
order, grouping, multiple results and register layout.

The acceptance test is original bytecode -> native Lua decompilation -> native
compilation with the original logical chunk path -> identical original bytes.
Start with scoreboard, then expand to all available 369 game targets. Analysis
parity alone does not satisfy this acceptance test. Decompiled source must not
contain embedded bytecode or depend on a lookup of existing decompiled sources.
