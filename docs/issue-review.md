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
| [7](https://github.com/ineedbots/hvk-tool/issues/7) | Deferred allocator/scope/layout consolidation. Removing public APIs or the existing legality pass requires a dedicated change that preserves validation and codec alignment. |
| [8](https://github.com/ineedbots/hvk-tool/issues/8) | Deferred opcode/target consolidation to a separate mechanical refactor with the corpus gate. |
| [9](https://github.com/ineedbots/hvk-tool/issues/9) | Removed duplicate serialization in editable disassembly and decompilation; borrowed auto-padding sets. Constant indexing and incremental parser depth remain pending. |
| [10](https://github.com/ineedbots/hvk-tool/issues/10) | Deferred recovery-module and console-test restructuring to a separate behavior-preserving change. |
| [11](https://github.com/ineedbots/hvk-tool/issues/11) | Example walkers skip symlinks using entry file types. Moving the Windows DLL helper tools under Cargo remains pending. |
| [12](https://github.com/ineedbots/hvk-tool/issues/12) | Replaced personal input paths with placeholders; labeled local-only artifact evidence in release-bundled docs. |
| [13](https://github.com/ineedbots/hvk-tool/issues/13) | Updated CLI description, platform status and module descriptions; marked the original plan historical and completed recovery work accordingly. |
| [14](https://github.com/ineedbots/hvk-tool/issues/14) | Documented address-width-sensitive light constants, text budgets, v1 grammar versioning, reserved words, depth limits, target matching and exit codes. |
| [15](https://github.com/ineedbots/hvk-tool/issues/15) | Pinned 39 independently regenerated C-reference hashes; public Windows/Linux CI generates and requires all 309 stress inputs. The live C test prints why it skips. Broader private-suite skip reporting remains pending. |
| [16](https://github.com/ineedbots/hvk-tool/issues/16) | Public CLI tests cover new output, refusal without force, replacement with force, path-alias protection and early refusal before parsing. |
| [17](https://github.com/ineedbots/hvk-tool/issues/17) | Added line diagnostics, disassembly-budget, keyword, statement-boundary, operand-overflow and deterministic bytecode/text mutation regressions. Dedicated stack-limit subprocess tests and sustained coverage-guided fuzzing remain pending. |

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
