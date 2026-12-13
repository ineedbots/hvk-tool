# Verification log

These historical checks used local inputs. Files under `artifacts/` are excluded from releases.

## Review verification, 2026-12-12

The platform manifests passed the source round trips listed in the
[target matrix](../README.md). Both T8 runs used the external identifier
dictionary. A separate PC run with `HVK_T8_HASH_NAMES` unset reproduced
4,785 of 4,793 occurrences. All eight failures matched the PS4 baseline
by relative path and diagnostic.

The C reference generated 39 PS3 and 39 Orbis outputs from the pinned
inline cases. Their complete byte hashes now run alongside the 39 T6 PC
hashes. See the [reference commands](../tests/fixtures/compiler-reference.md).

## T8 PS4 recovery

Validation of the shared recovery changes passes the Windows workspace tests,
Clippy, formatting and documentation checks; all 6,892 original T6 corpus files
across seven profiles pass exact codec, assembly and source checks. The 309
canonical-compiler stress inputs also pass. Linux x64 musl passes the shared
source regressions, the stress suite, and all 4,087 T8 binary/assembly checks
with 4,436 SHA-256 occurrence checks. That run covered public T7 regressions. Later private T7 measurements are in
[T7 PC](t7-pc.md) and [T7 PS4](t7-ps4.md).

## T6 development builds

The development builds were `artifacts/windows/hvk-tool.exe` and
`artifacts/linux/hvk-tool`. Linux used static linking. Windows dependency
inspection showed only system DLLs. Both generated `scoreboard-native.luac`
files matched the SHA-256 in `tests/fixtures/scoreboard/manifest.json`.

## T6 PC analysis and recovery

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
