# GitHub issue review

> Paths under `artifacts/` refer to ignored local development outputs, not files
> available in Git or release archives. This review is excluded from releases.

Reviewed 2026-12-07. This records implementation scope and remaining work;
GitHub issue closure depends on PR merge. Existing ARM64 work is included
alongside these fixes. Git branches and tags were in
sync with origin, and the most recent hosted CI and release runs were green.

| Issue | Action and remaining work |
| --- | --- |
| [1](https://github.com/ineedbots/hvk-tool/issues/1) | Fixed consumed-line diagnostics, conversion error context and deferred jump-label source lines; public regression tests. |
| [2](https://github.com/ineedbots/hvk-tool/issues/2) | Added early destination checks and exclusive-create fallback when hard links fail. Fallback preserves no-clobber behavior but is not atomic for readers; documented and tested with injected unsupported-link errors. |
| [3](https://github.com/ineedbots/hvk-tool/issues/3) | Escape `hmake` and `hstructure` fields; exact recovery regressions for both. |
| [4](https://github.com/ineedbots/hvk-tool/issues/4) | Reject disassembly exceeding the assembler's physical-line or byte budget; tests for instruction-count and hex-expansion cases. |
| [5](https://github.com/ineedbots/hvk-tool/issues/5) | End non-prefix expressions before a following statement. Six literal/constructor/function cases match their semicolon-separated equivalents; all six also match independent C bytecode exactly with the same logical chunk path. Documented the retained expression-depth cap. |
| [6](https://github.com/ineedbots/hvk-tool/issues/6) | Checked ABC/ABx and field patching ranges, limited BK encoding to RK-B operations, replaced the two reported table unwraps with errors. Public overflow unit tests and bytecode mutation checks. |
| [7](https://github.com/ineedbots/hvk-tool/issues/7) | Removed the unused public `codegen::Registers` helper; the engine retains its existing allocator. Compilation uses a non-recording mode of the same scope traversal, preserving legality checks without building discarded binding/name-use/capture tables. The codec counting writer now initializes compiler padding using the serialization traversal, replacing duplicated layout arithmetic. Library API removal is documented in [compiler notes](compiler.md). |
| [8](https://github.com/ineedbots/hvk-tool/issues/8) | Defined named physical opcodes and mnemonic names from one explicit numeric table; shared BK/call classification across assembly and analysis; replaced numeric opcode uses in compiler emission, specialization and operand validation. Canonical target names generate the CLI value enum and assembly parser, and the codec uses `Target::is_big_endian()`. Public tests pin all physical mappings, semantic IDs, RK-B bits and CLI target behavior. |
| [9](https://github.com/ineedbots/hvk-tool/issues/9) | Removed duplicate serialization in editable disassembly and decompilation; borrowed auto-padding sets. Added a first-use-preserving constant fingerprint index with collision equality checks and incremental expression-depth metadata; see [compiler performance](compiler-performance.md) for benchmarks and compatibility checks. |
| [10](https://github.com/ineedbots/hvk-tool/issues/10) | Split recovery into focused control, loops, Boolean, values, tables, calls/closures, snapshots and dispatch modules. Extracted long dispatch arms while preserving preparation and constructor/assignment sequencing. All six platform suites share fixture, exact-recovery, corpus and CLI helpers, with unique temporary directories cleaned on unwind. Snapshot cloning remains explicit; no allocation improvement is claimed. |
| [11](https://github.com/ineedbots/hvk-tool/issues/11) | Example walkers skip symlinks using entry file types. The unpublished `hvk-dev-tools` Cargo workspace member now owns the Windows DLL harness and patch module; CI formats and lints the workspace on Windows and Linux. The verification script builds through Cargo. The snapshot helper remains checked through its existing integration-test module. |
| [12](https://github.com/ineedbots/hvk-tool/issues/12) | Replaced personal input paths with placeholders; labeled local-only artifact evidence in release-bundled docs. |
| [13](https://github.com/ineedbots/hvk-tool/issues/13) | Updated CLI description, platform status and module descriptions; marked the original plan historical and completed recovery work accordingly. |
| [14](https://github.com/ineedbots/hvk-tool/issues/14) | Documented address-width-sensitive light constants, text budgets, v1 grammar versioning, reserved words, depth limits, target matching and exit codes. |
| [15](https://github.com/ineedbots/hvk-tool/issues/15) | Pinned 39 independently regenerated C-reference hashes; public Windows/Linux CI generates and requires all 309 stress inputs. The live C test prints why it skips. All optional private/reference branches now print explicit `SKIP:` reasons, including partial comparisons. README explains Cargo capture and early-return reporting; public CI exposes passing-test output. |
| [16](https://github.com/ineedbots/hvk-tool/issues/16) | Public CLI tests cover new output, refusal without force, replacement with force, path-alias protection and early refusal before parsing. |
| [17](https://github.com/ineedbots/hvk-tool/issues/17) | Added line diagnostics, disassembly-budget, keyword, statement-boundary, operand-overflow and deterministic bytecode/text mutation regressions. Added 1 MiB subprocess depth tests, dedicated 16 MiB processing stacks after reproducing Windows overflows, and three cargo-fuzz targets with public seeds and recurring CI campaigns; see [fuzzing](fuzzing.md). Bounded campaigns do not establish complete coverage. |

The follow-up refactors should each preserve the existing exact corpus checks.
Do not refresh pinned expected hashes from native compiler output alone; their
purpose is to detect self-consistent compiler/decompiler regressions.

## Verification evidence

Local ignored logs record targeted regressions and mutation checks
(`artifacts/issues-targeted-tests.log`), the full required-fixture Windows suite
(`artifacts/issues-final-windows-tests.log`) and static Linux suite
(`artifacts/issues-final-linux-tests.log`), and the ARM64 public suite with
all 309 generated stress cases under Cortex-A53 emulation
(`artifacts/issues-arm64-tests.log`). Formatting, Clippy, rustdoc and actionlint
checks pass. The local ARM64 executable and archive were refreshed with these
changes; the published v1.0.0 tag remains unchanged.

Initial full runs stopped because original PS5 input files were missing, not
because of bytecode mismatches. The final Windows and Linux runs use the SHA-256-verified
PS5 mirror described in [PS5 verification](ps5.md).

## Stack and fuzz follow-up

The 1 MiB subprocess tests reproduced Windows debug stack overflows in source
compilation and nested assembly parsing before the worker-stack fix. The full
required Windows and static Linux suites pass after the fix, including all
6,892 platform corpus inputs, 144 golden inputs and 309 generated stress cases.
Local logs: `artifacts/issue17-windows-tests.log` and
`artifacts/issue17-linux-tests.log`. The constrained-stack test also passes
under Cortex-A53 emulation (`artifacts/issue17-arm64-stack.log`).

The fuzz package locks libfuzzer-sys 0.4.13. Campaign tooling is pinned to
cargo-fuzz 0.13.2 and nightly-2026-12-07 (rustc d25cb0721). The added workflow
will run only after it is pushed/merged; local results do not establish that
hosted scheduled campaigns have already run.

Local AddressSanitizer campaigns used a 120-second budget per target,
10-second per-input timeout, 2 GiB RSS limit and 16 KiB input ceiling:

| Target | Executions | Reported duration | Result |
| --- | ---: | ---: | --- |
| bytecode | 22,681 | 129 seconds | Passed |
| assembly | 10,153 | 130 seconds | Passed |
| source | 10,670 | 125 seconds | Passed |

All 43,504 executions completed without a crash, sanitizer report, timeout or
round-trip assertion failure. Durations include startup/seed processing beyond
the requested campaign budget. Logs are `artifacts/issue17-fuzz-bytecode.log`,
`artifacts/issue17-fuzz-assembly.log` and `artifacts/issue17-fuzz-source.log`.
These are bounded local runs, not a claim of full coverage. Formatting,
Clippy, rustdoc and actionlint checks pass for this follow-up.

## Constant indexing and parser-depth follow-up

Issue #9's remaining compiler changes preserve constant first-use order and
carry depth metadata during parsing. See [compiler performance](compiler-performance.md)
for the implementation tradeoffs and repeatable benchmark command. The public
regressions include signed-zero bits, all constant variants, NaN rejection,
a full constant pool, and accepted/rejected depth boundaries. The same boundary
cases also pass against the pre-change parser at commit `6849402`.

The full required Windows and static Linux suites pass, including all 6,892
platform inputs, 144 golden fixtures and 309 stress cases. Logs:
`artifacts/issue9-windows-tests.log` and `artifacts/issue9-linux-tests.log`.
ARM64 under Cortex-A53 emulation passes the constant/parser regressions,
pinned reference hashes, all required stress cases and constrained-stack tests
(`artifacts/issue9-arm64-tests.log`). Formatting, Clippy and rustdoc checks pass.

AddressSanitizer fuzz runs completed 13,651 bytecode, 6,136 assembly and 3,709
source executions (23,496 total), without crashes, sanitizer reports, timeouts
or round-trip assertion failures. Logs: `artifacts/issue9-fuzz-bytecode.log`,
`artifacts/issue9-fuzz-assembly.log` and `artifacts/issue9-fuzz-source.log`.
Each target used a 120-second budget, 10-second input timeout, 2 GiB RSS limit
and 16 KiB input ceiling. These checks retain the existing pinned expectations.

Benchmark logs used for the documented comparisons are
`artifacts/issue9-before-complete.log`, `artifacts/issue9-after-complete.log`,
`artifacts/issue9-linux-before-bench-isolated.log` and
`artifacts/issue9-linux-after-bench-isolated.log`. The earlier Linux benchmark
logs without `-isolated` reused shared outputs and are not valid baseline
comparisons. The final Linux runs use separate target volumes and working
directories. Small-table end-to-end timings remain mixed and are reported
alongside the large-pool/parser improvements.

## Cargo development tools follow-up

Issue #11's remaining tooling work is implemented in the unpublished
`hvk-dev-tools` workspace package. The main package remains the default workspace
member. CI and release lint jobs now check the entire workspace, and DLL
verification builds the harness through Cargo with the repository's static-CRT
configuration even when invoked from another directory.

Local checks passed: workspace formatting and Clippy on Windows, workspace
Clippy and the unsupported-platform launcher on static Linux, the Windows x64
release harness build and usage-error path, and PowerShell syntax parsing.
No compiler, codec or decompiler runtime code changed. Oracle compilation was
not rerun because the previously supplied DLL path is no longer available;
building and linting the harness do not require the proprietary DLL.

## Opcode and target metadata follow-up

Issue #8's refactor preserves the physical opcode ABI while giving compiler
emission, specialization, assembly and decoding named constants. Mnemonic names
are indexed by their explicitly declared opcode numbers. Shared predicates own
BK and call membership, while semantic operation IDs remain unchanged. A single
target-name declaration generates the enum's CLI values and canonical names;
the assembly parser uses that same enum, and scalar codec paths share the
target's byte-order predicate.

The full required Windows and static Linux suites pass, including all 6,892
platform inputs, 144 golden fixtures and 309 stress cases. Logs are
`artifacts/issue8-windows-tests.log` and `artifacts/issue8-linux-tests.log`.
No pinned hashes were changed. Public regressions pin all 77 physical names and
semantic mappings, inspect all 128 physical opcode values for support and RK-B
classification, and cover canonical target names, widths, byte order, CLI
defaults and global target arguments before/after the subcommand.

ARM64 under Cortex-A53 emulation passes the new metadata/CLI tests, core codec
and assembly regressions, pinned compiler hashes, all 309 required stress cases
and constrained-stack checks (`artifacts/issue8-arm64-tests.log`). Workspace
Clippy passes on Windows and Linux; formatting, rustdoc and diff checks pass.
This does not claim a full private corpus run or physical-device test on ARM64.

## Recovery modules and shared platform tests

Issue #10's recovery implementation now lives under `src/decompiler/recover/`,
with an 86-line dispatcher and separate control, loops, Boolean, values, tables,
calls/closures and snapshot modules. Constructor stores still bypass ordinary
parallel-assignment recovery when absorbed into a constructor. Snapshot clones,
error paths, preparation order and consumed-work accounting remain unchanged.
No snapshot allocation improvement is claimed.

All six non-PC platform suites keep their test names, hand-authored byte arrays,
platform-specific boundary checks and pinned manifests. Shared helpers own
fixture validation, exact source recovery, full corpus checks and CLI exercises.
CLI checks additionally recompile recovered source and verify no-clobber output
preservation. Temporary directories use exclusive creation with unique names
and a Drop guard; regression checks cover uniqueness and nested-file cleanup
during unwinding as well as normal cleanup.

The full required Windows and static Linux suites pass with all 6,892 platform
inputs, 144 golden fixtures and 309 stress cases. Logs:
`artifacts/issue10-windows-tests.log` and `artifacts/issue10-linux-tests.log`.
ARM64 Cortex-A53 emulation passes public platform fixtures/CLI tests, recovery
regressions, all 309 required stress cases and constrained-stack checks
(`artifacts/issue10-arm64-tests.log`); private platform corpora were not supplied
to that ARM64 run. A local token comparison confirmed 49 pre-existing moved
methods unchanged apart from visibility, module paths and formatting
(`artifacts/issue10-move-audit.log`). Extracted dispatcher handlers are covered
by the regressions and exact corpus gate. Workspace Clippy passes on Windows
and Linux; formatting, rustdoc and diff checks pass. Pinned expectations remain
unchanged.

AddressSanitizer campaigns completed 95,548 bytecode, 46,577 assembly and 38,458
source executions (180,583 total), without crashes, sanitizer reports, timeouts
or round-trip assertion failures. Logs: `artifacts/issue10-fuzz-bytecode.log`,
`artifacts/issue10-fuzz-assembly.log` and `artifacts/issue10-fuzz-source.log`.
Each used a 120-second budget, 10-second per-input timeout, 2 GiB RSS limit and
16 KiB input ceiling. Two initial launches failed during concurrent toolchain
installation before executing tests; reruns passed after verifying the installed
nightly toolchain. These bounded campaigns do not establish full coverage.

## Compiler validation and layout follow-up

Issue #7 removes the unused public register allocator and documents the library
API change; engine register allocation and compile entry points are unchanged.
`scope::validate` shares the analysis visitor with recording disabled, retaining
local counts, function/loop/vararg context and the original depth/error order.
Full binding analysis remains available. Public boundary regressions compare
validation and analysis on active locals, parameters, lexical scopes, function,
block and expression depth, break and vararg uses. A unit check verifies that
validation retains no binding or function-analysis tables.

Compiler padding now uses the codec writer in counting mode, which records
prototype padding lengths without copying payloads into a serialized buffer.
The ordinary writer uses the same traversal and keeps exact-padding semantics.
The counting pass validates codec limits before modifying a chunk. Tests cover
all seven targets, every constant kind, null strings, hashes, nested siblings,
all absolute alignment residues, repeated initialization and failure handling.
This also means oversized compiler-created chunks fail during compilation
rather than waiting for a subsequent serialization call.

Validation passes for the full required Windows and static Linux suites,
including all 6,892 platform inputs, 144 golden fixtures, 309 stress cases,
scoreboard and the earlier 369-input subset. Logs are ignored local evidence:
`artifacts/issue7-windows-tests.log` and `artifacts/issue7-linux-tests.log`.
ARM64 Cortex-A53 emulation passes scope/layout unit and integration boundaries,
codec/assembly, pinned compiler comparisons, all required public stress cases
and constrained-stack tests (`artifacts/issue7-arm64-tests.log`). Private
platform corpora were not supplied to the ARM64 run. Workspace Clippy passes
on Windows and static Linux; formatting, rustdoc and diff checks pass.

AddressSanitizer campaigns used the previously pinned toolchain and 120-second
budget per harness, timeout 10 seconds, RSS limit 2 GiB and max input 16 KiB.
Bytecode completed 113,519 executions in 121 seconds; assembly 50,164 in 123;
source 34,668 in 123. All 198,351 executions passed without crashes, sanitizer
reports, timeouts or round-trip assertion failures. Logs are
`artifacts/issue7-fuzz-{bytecode,assembly,source}.log`. These bounded campaigns
do not establish complete coverage. No pinned hashes or private inputs changed.

All currently open issues have implementations in PR #19 (#15/#17) or PR #20
(#7/#8/#9/#10/#11). They remain open pending review and merge; no release tag
or published artifact was changed by these follow-ups.

## PR review follow-ups

PR #19 now asserts the actual compilation limits for grouped expressions
(126 groups), additive chains (128 operands), indexed chains (127 suffixes)
and returned nested functions (63 levels), plus the specific error one step
above each limit. Supported deep compiler fixtures must recover and recompile
byte for byte. At the deepest accepted additive/indexed shapes, recovery must
report its explicit method-resolution depth limit. The synthetic prototype
fixture asserts its explicit unsupported implicit-return diagnostic instead of
silently discarding errors. Direct `--include-ignored` invocation skips the
child driver when `HVK_STACK_CASE` is absent. Raw chunks with `hmake` and
`hstructure` globals test both reads and assignments and require the explicit
unsupported-global diagnostic.

PR fuzz jobs now replay restored/public corpora with `-runs=0 -seed=1`; mutation
campaigns run on master, scheduled and manually dispatched jobs. PR jobs only
restore corpus caches; successful master jobs save them. Weekly jobs minimize
restored corpora first. A pinned cargo-fuzz binary cache avoids repeated tool
compilation. Static/release CI exposes `SKIP:` output. The assembly harness also
checks checked-assembly parity whenever that entry point accepts an input.
Windows and static Linux targeted tests pass in debug and release, including
`--include-ignored`; ARM64 Cortex-A53 emulation passes release regressions.
Actionlint 1.7.12 and formatting pass. The corpus-minimization command passes
on a copied 20-input public-derived assembly corpus. The assembly ASAN harness
passes replay and 48,316 mutation executions (124 seconds); logs are ignored
`artifacts/review19-*` outputs. The optional batch-stack API is deferred.

PR #20 restores auto-detected truncated-prefix checks for Xbox 360/PS4 fixtures.
The temporary-directory guard is shared in `tests/common/temp_dir.rs`; its
unwind/uniqueness test now runs once in `tests/temp_dir.rs`. Constant index
entries store a single candidate inline and allocate a vector only on an
unequal fingerprint collision. A forced-collision regression pins equality,
signed-zero behavior, candidate reuse and serialized first-use order. Earlier
benchmark figures predate this allocation change and have not been refreshed.

The updated constant/storage tests, pinned compiler comparisons, required
public stress cases, stack tests and Xbox 360/PS4 fixtures pass under ARM64
Cortex-A53 release emulation (`artifacts/review20-arm64.log`); private platform
roots were not supplied to that run. Workspace Clippy passes on Windows and
static Linux; formatting, actionlint, rustdoc and diff checks pass. All three
ASAN corpus replays pass (709 bytecode, 1,437 assembly and 1,319 source
executions), followed by 30,298 source mutation executions in 121 seconds.
No crashes, sanitizer reports, timeouts or round-trip assertion failures were
reported (`artifacts/review20-fuzz.log`). These bounded runs are not complete
coverage proofs.

Full required Windows and static Linux suites pass after the allocation/helper
changes: all 6,892 platform inputs, 144 golden fixtures, 309 stress cases,
scoreboard, earlier 369-input subset and public regressions. No pinned expected
hashes changed. Logs are ignored `artifacts/review20-windows-tests.log` and
`artifacts/review20-linux-tests.log`. PR #19 hosted checks also pass at a5d696e.
