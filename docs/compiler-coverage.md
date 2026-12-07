# DLL coverage and generated compiler inputs

> Paths under `artifacts/` describe local development outputs. They are ignored
> by Git and are not included in release archives; regenerate them using the
> documented tools and your own reference inputs.

The development tools measure the supplied Windows x64 HavokScript DLL while
compiling source, then compare bytecode and decompiler round trips. They do not
execute the compiled Lua. They do not add dependencies to the portable CLI.

## Setup

Requirements: Python 3.11+, the existing Rust DLL harness and release CLI, the
pinned DLL documented in [havok-dll-oracle.md](havok-dll-oracle.md), and Windows
x64 DynamoRIO with drcov. IDA with the DLL's symbols and local MCP server is
needed once to export a static coverage map. It is not needed for subsequent
collection using that map.

The initial smoke run used DynamoRIO `cronbuild-11.92.20791`, Windows archive:

```text
https://github.com/DynamoRIO/dynamorio/releases/download/cronbuild-11.92.20791/DynamoRIO-Windows-11.92.20791.zip
SHA256 5d76fae2b2e5d64de5ef72a9ec36387277d5c798f1b307f08f283e2787d5b464
```

That build lost instrumentation control for some inputs and left empty logs.
The behavior was resolved locally by building upstream
[PR 8263](https://github.com/DynamoRIO/dynamorio/pull/8263), which handles
`NtContinueEx` continuations used by `longjmp` on recent Windows
([issue 8262](https://github.com/DynamoRIO/dynamorio/issues/8262)). This changes
the instrumentation runtime, not the HavokScript DLL or harness. Use this fixed
build for the final reports below. The upstream change was unmerged when tested.

Pinned source commit: `25bf6d00b838c3d1f05d1e9cd7bc9aa61a7187c3`.
Source archive SHA-256:
`dcacd3c3ebc903e089729ece238386d1bbfb89d80fb3fc53925d8dab07906c2e`.
Build with Visual Studio 2022 C++ tools, CMake, and Perl (Git for Windows provides
Perl at the path below; change it if installed elsewhere):

```powershell
New-Item -ItemType Directory -Force artifacts/coverage-tools | Out-Null
curl.exe -L --fail 'https://codeload.github.com/DynamoRIO/dynamorio/tar.gz/25bf6d00b838c3d1f05d1e9cd7bc9aa61a7187c3' -o artifacts/coverage-tools/dynamorio-ntcontinueex.tar.gz
Get-FileHash artifacts/coverage-tools/dynamorio-ntcontinueex.tar.gz -Algorithm SHA256
tar -xf artifacts/coverage-tools/dynamorio-ntcontinueex.tar.gz -C artifacts/coverage-tools
cmake -S artifacts/coverage-tools/dynamorio-25bf6d00b838c3d1f05d1e9cd7bc9aa61a7187c3 -B artifacts/coverage-tools/dr-fixed-build -G 'Visual Studio 17 2022' -A x64 -DPERL_EXECUTABLE='C:/Program Files/Git/usr/bin/perl.exe' -DBUILD_TESTS=OFF -DBUILD_SAMPLES=OFF -DBUILD_DOCS=OFF -DBUILD_DRSTATS=OFF
cmake --build artifacts/coverage-tools/dr-fixed-build --config RelWithDebInfo --target dynamorio drcov drrun drconfig drpreinject --parallel 8
```

Keep dependencies under ignored artifacts. Collection accepts binary drcov
version 3, module-table version 5 logs. Other layouts fail explicitly; empty
logs fail coverage collection even when compilation succeeds. The collector
disables DynamoRIO message boxes so unattended failures remain in diagnostic
logs. The documentation for
[drcov](https://dynamorio.org/page_drcov.html) explains the underlying basic-block
collector; [DynamoRIO deployment](https://dynamorio.org/page_deploy.html) describes
`drrun -t`.

From the repository root, with the DLL already open and analyzed in IDA:

```powershell
python tools/export-havok-coverage-map.py --output artifacts/coverage-tools/havok-map.json
```

The default MCP endpoint is `http://127.0.0.1:13337/mcp`; override with
`--endpoint`. This queries functions, CFG blocks and instruction addresses/sizes.
It does not edit the IDA database. The resulting metadata, including proprietary
symbol names, stays under ignored artifacts. The map records the DLL file hash;
the collector rejects a DLL/map hash mismatch.

Build the harness as described in its documentation. The default CLI locations
are `artifacts/windows/havok-dll-compiler.exe` and
`artifacts/windows/hvk-tool.exe`; `--harness` and `--native` override them.

## Baseline collection

```powershell
python tools/havok-coverage.py --dll 'C:/path/to/HavokScript_Release.dll' --drrun artifacts/coverage-tools/dr-fixed-build/bin64/drrun.exe --map artifacts/coverage-tools/havok-map.json --golden-root artifacts/golden --dump-root 'C:/path/to/t6-pc-dump' --output artifacts/coverage-baseline-final --jobs 8
```

Both `native` and `t6-experimental` profiles run separately by default. Select
one using `--profiles native` or `--profiles t6-experimental`. Use `--limit 2`
for a smoke test. Output directories must be new. Each independent process has
a default 30-second timeout; `--timeout` changes it. On Windows a timeout kills
the instrumentation process tree. `--jobs` controls concurrent input jobs;
results and incremental coverage are merged in input order.

Golden inputs retain logical chunk path `test.lua`. Full-PC inputs are checked
against the tracked SHA-256 manifest and decompiled with the release CLI first;
their logical path omits the fastfile directory. Coverage records the source's
DLL compilation, including initialization, dumping and teardown. The subsequent
round-trip DLL compilation is deliberately outside the coverage collection.

## Generated inputs

```powershell
python tools/generate-havok-stress.py --output artifacts/havok-stress-final --seed 1412845635 --count 256
python tools/havok-coverage.py --dll 'C:/path/to/HavokScript_Release.dll' --drrun artifacts/coverage-tools/dr-fixed-build/bin64/drrun.exe --map artifacts/coverage-tools/havok-map.json --inputs artifacts/havok-stress-final/manifest.json --baseline artifacts/coverage-baseline-final --c-compiler ../hksc/build/windows/hksc.exe --output artifacts/coverage-stress-final --jobs 8
```

The generator emits 53 fixed cases plus the requested number of deterministic
random cases. It records the seed, generator hash, source hashes, features and
logical chunk paths. The default seed is hexadecimal `0x54365043`. It covers
operators, lexical escapes, all string byte values, BOM/mixed line endings,
float32 boundaries and rejected NaN folding,
assignments, multiple results, closures, recursion, scope closing, calls,
mixed Boolean graphs, loops, table batching/constant thresholds, register
pressure, long strings and long jumps. Inputs compile without executing Lua;
expressions are allowed to contain division by zero or values that would fail
at runtime.

For the T6 profile, each successfully compiled source follows:

```text
source -> patched DLL --------------------> reference bytes
source -> Rust compiler ------------------> compare exact bytes
source -> C compiler (when supplied) ------> compare exact bytes
reference bytes -> Rust decompiler --------> recovered source
recovered source -> Rust compiler ---------> exact gate inside decompiler
recovered source -> patched DLL -----------> compare exact bytes
```

For existing fixtures the DLL and Rust outputs must also match the original
golden/game SHA-256. The native DLL profile has a different bytecode format and
is measured for coverage only; its bytes are not compared to T6 bytes.

The collector returns nonzero for compilation, coverage, comparison or
round-trip failures. A nonzero exit can therefore indicate a discovered
unsupported decompiler case rather than a collection failure. Inspect the
separate columns and logs; failures are retained and never turned into passing
cases. A DLL rejection is recorded even if the Rust compiler accepts the input.

## Reading the reports

| Artifact | Meaning |
| --- | --- |
| `cases.tsv` | Per-input/profile statuses, output hashes and incremental coverage. |
| `summary.json` | Per-profile totals and status counts. |
| `provenance.json` | DLL before/after hashes, tool/source hashes, arguments and timing. |
| `collector-source.py` | Snapshot of the collector used for this run. |
| `<profile>/functions.tsv` | Static function/block/instruction totals and observed hits. |
| `<profile>/uncovered-compiler-blocks.json` | Unhit block RVAs, containing symbols and CFG successors for IDA inspection. |
| `<profile>/observed-dll-blocks.json` | Unique observed `(RVA, size)` ranges, independent of ASLR. |
| `<index>/input.json` | Original input identity, logical path and source hash. |
| `<index>/<profile>/` | Raw drcov logs, bytecode, diagnostics and recovered source. |

Only the target DLL's module records contribute to DLL coverage. Overlapping
dynamic blocks are merged as address intervals. A static block is counted hit
when its entry instruction executes; static instructions are counted at their
addresses. Dynamic block splitting does not inflate these static denominators.
These are basic-block/instruction metrics, **not edge, condition or path
coverage**. Raw dynamic block-range counts can vary with runtime behavior.

The compiler scope is an explicit symbol-based candidate selection: lexer,
parser/preprocessor, code generator, constant-folding optimizer, serializer and
compiler entry/error routines. Other DLL code is reported separately. This is
not a proof that all selected blocks are reachable with T6 compiler settings.
For example, the preprocessor has many callbacks unused with the current
settings; structure/type extensions and error handling also remain in this
candidate denominator. Refine/classify those gaps before proposing a target
percentage. Optimizations embedded in code-generator functions appear in the
codegen group rather than the small separately named optimizer group.

The eight fully replaced routines are reported as `replaced-excluded` in the
patched profile and excluded from compiler novelty. Their patched entry stubs
are not evidence that the original implementations executed. The function
containing the changed global-cache branch is labelled `modified_branch`.
Replacement code executes in the harness and is outside the DLL coverage
metric. The native profile retains the original routines in its denominator.

`--baseline` validates DLL/map, instrumentation and executable identity and
reports new compiler instruction
addresses relative to that run. `new_compiler_instructions` is attributed in
input order, so it can select a smaller coverage-preserving seed corpus. It
does not establish that an input adds a new branch outcome or semantic behavior.

## Verification and next experiments

```powershell
python tools/test-havok-coverage.py
```

The independent tests check module filtering, binary payload validation,
unsupported layouts, interval accounting, static block/instruction hits and
replacement exclusion. Integration checks must additionally verify that
instrumented output equals uninstrumented reference bytes.

Combine completed runs without invoking the compiler again:

```powershell
python tools/summarize-havok-coverage.py --map artifacts/coverage-tools/havok-map.json --runs artifacts/coverage-baseline-final artifacts/coverage-stress-final --output artifacts/coverage-combined-final
```

This validates matching DLL, map, instrumentation and compiler executables,
unions the recorded DLL ranges, and writes combined function/uncovered-block
reports, status counts, `failures.json` and provenance hashes. Inspect
`coverage-combined-final/` for overall coverage; the stress run's own summary
describes only its inputs, with novelty measured against the baseline.

## Initial results, 2026-12-06

Authoritative local reports use the fixed instrumentation build and corrected
generator: `artifacts/coverage-baseline-final/`, `artifacts/coverage-stress-final/`
and `artifacts/coverage-combined-final/`. Earlier smoke/debug reports are retained
for diagnosis and are not the final results. All final coverage logs parsed
successfully, and the DLL hashes before/after were unchanged.

| Inputs | T6 DLL / Rust / C-reference byte equality | Decompiler + exact Rust/DLL round trip |
| --- | --- | --- |
| 144 C goldens | 144/144 (existing C golden bytes) | 121/144 |
| 1,170 original game chunks | 1,170/1,170 (original game bytes; C independently checked previously) | 1,170/1,170 |
| 309 generated sources | 309/309 (fresh C compilation for every source) | 244/309 |

All 309 generated sources also compiled with the untouched native DLL profile.
Of the 144 goldens, native buffer loading rejected the shebang source; the T6
harness's file-loader normalization accepted it and matched the C golden.

The generated suite added **99 compiler instruction addresses in each profile**:
93 in the lexer and 6 in code generation. Incremental contributors were the
lexical fixture (73), UTF-8 BOM (3), mixed line endings (17) and 32-local register
case (6). These are observed gains in this run, not new semantic paths or a
guarantee of identical coverage counts under different allocation/runtime
conditions. Many random inputs added no instruction coverage but still exposed
decompiler limitations.

Combined static instruction coverage for selected symbol groups:

| Group | Untouched native profile | Patched T6 profile |
| --- | --- | --- |
| Lexer | 1,050/1,501 (70.0%) | 1,050/1,501 (70.0%) |
| Code generator | 8,318/11,738 (70.9%) | 8,178/11,698 (69.9%) |
| Parser + preprocessor candidate scope | 2,217/10,499 (21.1%) | 2,210/10,499 (21.0%) |
| Serializer | 920/2,775 (33.2%) | 343/1,521 (22.6%) |
| Separately named constant-folding optimizer | 94/101 (93.1%) | Replaced; excluded |

These broad denominators include disabled preprocessor callbacks, non-stripped
serialization and dialect extensions. They are not percentages of reachable T6
compiler functionality. The native and T6 denominators differ because replacement
routines are excluded only from the patched profile.

The 65 generated recovery failures were: 29 non-forward conditional cases,
3 while-conjunction cases, 27 instruction-count mismatches at the exact gate,
5 stack-size mismatches at the gate, and 1 multiple-result/local-boundary case.
The 23 golden recovery failures are recorded separately. The collector exits
nonzero for these findings; it never emits approximate source to hide them.
All original game-corpus recovery checks still pass.

### Decompiler follow-up

All 65 generated recovery failures above have since been fixed: **309/309**
stress inputs now pass exact recovery and native recompilation. Fresh patched-DLL
compilation of recovered source also matches every target, and an additional C
compiler run on every recovered source matches 309/309. The subsequent golden
recovery work also fixes all 23 initial golden failures: **144/144** now recover
exactly, and the original 1,170-file game corpus still passes completely.

The updated proof is in `artifacts/decompiler-fixed-oracle/` and
`artifacts/decompiler-recovered-c-proof/`. The earlier coverage reports retain
their original executable hashes and initial failure counts; they are historical
evidence rather than reports from the updated decompiler. Collect a fresh matching
baseline before comparing coverage with a changed executable. Generated source
and bytecode hashes are pinned in `tests/fixtures/decompiler-stress/manifest.tsv`.
The 144 C golden bytecode identities are separately pinned in
`tests/fixtures/decompiler-goldens/manifest.tsv`; set
`HVK_REQUIRE_DECOMPILER_GOLDENS=1` with `HVK_GOLDEN_DIR` to require their recovery
test rather than silently skipping it.

### Complete independent verification

The final matrix covers 144 C goldens, 1,170 original-game identities and 309
generated inputs (1,623 cases). Run from the repository root with new output
directories:

```powershell
python tools/havok-coverage.py --dll 'C:/path/to/HavokScript_Release.dll' --drrun artifacts/coverage-tools/dr-fixed-build/bin64/drrun.exe --map artifacts/coverage-tools/havok-map.json --golden-root artifacts/golden --dump-root artifacts/full-pc-verified-inputs --inputs artifacts/havok-stress-final/manifest.json --profiles t6-experimental --native artifacts/windows/hvk-tool.exe --c-compiler ../hksc/build/windows/hksc.exe --output artifacts/decompiler-complete-oracle --jobs 8
python tools/verify-recovered-c.py --report artifacts/decompiler-complete-oracle --compiler ../hksc/build/windows/hksc.exe --output artifacts/decompiler-complete-c-proof --expected-count 1623 --jobs 8
```

The first command compares source compilation across Rust, C and the patched
DLL, checks existing targets, decompiles the resulting bytes, and recompiles
recovered source with Rust and the DLL. The second independently recompiles
every recovered source with C and compares its complete bytecode hash. Both
write per-case results and provenance, and fail on mismatches. No Lua executes.
All 1,623 cases passed both commands. The final binary's recovered sources are
also byte-identical to these independently verified sources, recorded with final
Windows/Linux executable hashes in `artifacts/decompiler-final-source-parity.json`.

During the final tests, the original dump directory no longer contained the
full corpus. `artifacts/full-pc-verified-inputs/` was reconstructed from archived
targets, with all 1,170 files checked against the tracked original-game manifest
before use. Its provenance records the archive report and manifest hashes. The
original dump was not changed. Substitute any complete corpus directory whose
files match the same manifest for `--dump-root`.

## Next experiments

The next feedback loop is to inspect uncovered compiler blocks in IDA, classify
disabled/extension/error paths, and add targeted valid source cases. Preserve
any input adding relevant coverage or exposing a disagreement. Minimize
disagreements and promote them into permanent regressions. A grammar-aware
coverage-guided mutator and automatic failure reducer are subsequent work;
the initial deterministic generator does not implement either.

Coverage does not establish compiler correctness. The patched DLL is a modified
reference: its float handling and serialization contain harness code. Maintain
the untouched native-profile measurements, C reference and original game bytes
alongside it. Passing every current input does not establish universal 1:1
compiler or decompiler behavior.
