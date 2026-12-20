# Verification log

These historical checks used local inputs. Files under `artifacts/` are excluded from releases.

## T8 game-linked compiler, 2026-12-16

The [T8 PC shipping-image oracle](t8-game-oracle.md) checked 339 sources. All
332 accepted sources match native bytes, native recovered-source recompilation
and game recovered-source recompilation, using the three-entry authored-input
hash display map. Four invalid sources are rejected by both; bare hash-name
values, numeric `xh` and unsupported `hl` are recorded as three native syntax
extensions. The pinned dump is unchanged. The separate 256-byte require probe
records an oracle abort and fails, while 255 bytes compile exactly.

This exposed float32 modulo rounding in T8 PC and the need to quote mapped hash
values in recovered source. After the changes, all 4,793 PC and 4,436 PS4 corpus
file identities pass their complete native gates (4,087 unique PS4 source
roundtrips), with the existing external function-name dictionary. Canonical
execution of the PS4 compiler remains unverified. The Windows workspace suite,
public oracle fingerprints, formatting and Clippy pass.

## T6 game-linked compiler, 2026-12-16

The [T6 PC multiplayer oracle](t6-game-oracle.md) checked 322 inputs: all 318
accepted inputs match native compilation and both compiler roundtrips after
decompilation; three invalid inputs are rejected by both. One enabled `hl`
case records an intentional native extension because this x86 build lacks
`HKS_UI64API`. The original scoreboard source compiles to the exact target.
The game image hash remains unchanged. All 1,170 shipping T6 PC chunks still
pass native source roundtrips. Four stress fingerprints now use the game's
float32 modulo results rather than older C/patched-DLL results; the remaining
305 hashes are unchanged. Nine additional public focused fingerprints pin this
game compiler's behavior. This verifies one PC build, not all T6 platforms.

## T7 game-linked compiler, 2026-12-16

The [dedicated-server harness](t7-game-oracle.md) invoked the pinned T7 PC
compiler and serializer without changing their instructions. Of 326 authored
inputs, all 323 accepted inputs matched native compilation exactly; three were
rejected by both compilers. All 323 canonical chunks decompiled and recompiled
exactly through both the native and game compilers. The final image digest
matched the pre-run digest. Public tests now check 14 focused compiler
fingerprints, including modulo precision regressions discovered by this oracle.
The Windows workspace passed 216 tests, with 19 private/hardware tests ignored;
formatting and Clippy passed. This is finite-suite evidence for one T7 PC
dedicated-server build, not complete code coverage or verification of T6/T8.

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

### Review rerun repair (2026-12-20)

The hardened differential runner exposed an isolated T8 oracle bootstrap failure:
rejected sources repeatedly accessed a stale system function address during
exception cleanup, eventually producing a stack-overflow message. Debugging the
first access violation identified the second linked CRT's encoded FLS cache at
`0x12d56ac0` (slots 2/3). Rebinding both CRT copies' `FlsGetValue`/`FlsSetValue`
entries restores ordinary rejection diagnostics without compiler code patches.
The previously frozen executable reproduces the fault too; it is independent of
the new snapshot filenames. The harness now links at `0x140000000` without EXE
randomization to avoid occupying the fixed dump mapping itself.

The rerun also caught a runner classification gap: native disabled-integer-literal
errors have no byte offset. The CLI now explicitly labels compiler-phase errors,
so both positioned and unpositioned compiler diagnostics are distinguishable from
input/output failures. Regression tests cover missing files, protected outputs,
syntax errors, disabled integer literals and runner status classification.

The repaired full T8 run (`artifacts/t8/oracle/review-fixed-final/report.json`)
contains 332 accepted byte-exact cases, including exact native and game
recompilation of recovered source, four shared clean rejections and three native
extensions. Focused T6 and T7 checks also pass with the hardened runner. Workspace
tests, workspace Clippy and i686 oracle Clippy pass.

The separate boundary run (`artifacts/t8/oracle/review-fixed-boundary/report.json`)
still records `require-256` aborting with `0xc0000409`, and deliberately exits 1.
This known isolated-oracle limitation remains a failure; it is not counted as
syntax parity or concealed in the accepted-input suite. The 255-byte case passes.

### T8 require mappings (2026-12-20)

Added 4,478 verified module paths to the optional repository hash map. Filenames
from T8 exports and T7 manifests account for 18,233 of 18,245 encoded-string
occurrences across the cached readable T8 PC/PS4 exports. The dictionary now
contains 18,224 entries. Each added path passes the native hash validator.

The writer recovers quoted-require syntax only where the T8 lexer can recreate
the exact stored string. Unknown paths, conflicting mappings, ordinary string
uses and non-T8 profiles remain unchanged. All 9,229 cached compiled T8
occurrences passed mapped recovery and a second explicit comparison of rebuilt
bytes against their cached inputs. Readable exports are in
`artifacts/t8/require-readable/{pc,ps4}`. The game-linked focused run at
`artifacts/t8/oracle/require-mapping/report.json` passed 23 accepted cases with
exact native and canonical recompilation, four shared rejections and three
explicit native extensions. Its map includes `a/b` to exercise recovered
require syntax rather than leaving the encoded argument untouched.

Initially five encoded values remained unresolved: `0501c64f03fcbffe`, `13b9be7a3bb18b43`,
`42532ef6b6f817cc`, `46c682fb7f8b97de`, and `7ba86678eab61fd3`. References are
in `ui/main.lua`, `ui/base.lua`, and `lua/lobby/lobbydebug.lua`, including
development/profile branches and older Zod/DOA HUD imports.
Hash equality establishes a usable path, not its original case or spelling.

Nine additional user-supplied mappings independently match the T8 hash routine,
including `!=` and `<`, bringing the dictionary to 18,233 entries. All eleven
hash-map tests pass with the combined dictionary.

The remaining five paths were then recovered from the T7 playtest source in
KingslayerKyle/T7LuaRepo at commit `5f45af23887a1d850fba748c45a16ab746da3600`.
The [main imports](https://github.com/KingslayerKyle/T7LuaRepo/blob/5f45af23887a1d850fba748c45a16ab746da3600/Dumps/PS4_Playtest_2017-02-23/ui/main.lua)
name `ui/uieditor/menus/core_dev_require`, `ui/uieditor/menus/hud/zm_zod_require`
and `ui/uieditor/menus/hud/cp_doa_require`; the
[base imports](https://github.com/KingslayerKyle/T7LuaRepo/blob/5f45af23887a1d850fba748c45a16ab746da3600/Dumps/PS4_Playtest_2017-02-23/ui/base.lua)
name `ui/rat/rat` and `ui/lui/luidev`. All five independently reproduce their T8
hashes. The filename-only T7 pass missed two names present only as imports.

The final dictionary contains 18,238 entries, including 4,483 module paths.
`artifacts/t8/require-resolution-complete/report.json` records zero unresolved
encoded values and all 18,245 occurrences resolved. Repeated mapped recovery
and explicit recompilation checks passed for all 9,229 cached PC/PS4 chunks;
the refreshed readable exports remain in `artifacts/t8/require-readable`.
