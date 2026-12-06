# Native T6 decompiler port

The first implemented layer is bytecode analysis. Lua reconstruction and the
Lua writer are still pending; the CLI `decompile` command continues to report
that source decompilation is not implemented. No C# engine is invoked at runtime.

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

Next are the decompiler AST and Lua writer, pending temporary/local recovery,
table and call reconstruction, closures and name-hash constraints, followed by
the control-flow structuring in `FunctionDecompiler.Control.cs`. Reconstruction
must preserve evaluation order, grouping, multiple results and register layout.

The acceptance test is original bytecode -> native Lua decompilation -> native
compilation with the original logical chunk path -> identical original bytes.
Start with scoreboard, then expand to all available 369 game targets. Analysis
parity alone does not satisfy this acceptance test. Decompiled source must not
contain embedded bytecode or depend on a lookup of existing decompiled sources.
