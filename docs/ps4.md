# T6 PS4 (Orbis)

> Paths under `artifacts/` describe local development outputs. They are ignored
> by Git and are not included in release archives; regenerate them using the
> documented tools and your own reference inputs.

Select `--target t6-ps4` for compile, decompile, disassemble or assemble.
PC64 shares the binary header/layout; select its identity explicitly with
`--target t6-pc64` (see [PC64 verification](pc64.md)). The PS4 target is
x64, little endian, format 13, with 32-bit instructions and float32
numbers. The supported header is `1b4c7561510d0104080404000000`.
Host executable architecture does not affect the bytecode profile.

Unlike PC, PS4 uses 64-bit size_t values for instruction counts, constant string
lengths and lightuserdata values. Type-name lengths, prototype metadata,
constant/child counts and hash fields remain 32-bit. UI64 constants remain
64-bit on every target. Instruction data remains aligned to 4 bytes.
The shared in-memory lightuserdata representation is now u64; serialization
rejects values that exceed a 32-bit target's width. Explicit `--integer-literals`
accepts 64-bit `hi` values on PS4 and retains the PC/Xbox 360 width checks.

The supplied `C:/path/to/ps4-dump` contains 324 compiled `.lua` files,
organized by fastfile. All 324 pass codec, raw/editable assembly, and native
source recovery/recompilation with complete byte equality. Each recovered source
also compiles with the pinned C reference's `-morbis` target to bytes identical
to its original game target. The independent C comparison is recorded in
`artifacts/ps4-c-oracle-final/report.json`, including executable, fixture, verifier,
source and output identities and per-case compiler logs. A separate full-width
lightuserdata/UI64 smoke source also matches C exactly.

Original game assets and recovered sources are private ignored artifacts.
`tests/fixtures/ps4/manifest.tsv` pins all 324 target SHA-256 hashes and paths.
A hand-authored binary fixture independently checks the mixed field widths,
64-bit lightuserdata, UI64, strings, float32, instruction words and hashes.
Tests reject truncations, huge/overflowing size counts and narrowing wide
lightuserdata to PC or Xbox 360. CLI tests cover all commands and reject target
mismatches without publishing output.

```powershell
$env:HVK_PS4_ROOT = 'C:/path/to/ps4-dump'
$env:HVK_REQUIRE_PS4 = '1'
cargo test --release --locked --test ps4
python tools/verify-console.py --target t6-ps4 --root C:/path/to/ps4-dump --native artifacts/windows/hvk-tool.exe --c-compiler ../hksc/build/windows/hksc.exe --output artifacts/ps4-c-oracle --jobs 4
```

The verifier's output directory must be new. Logical chunk paths omit the
fastfile directory and must reproduce the original main function hash.
Decompilation still requires exact native recompilation before returning source;
there is no approximate mode or runtime dependency on the C compiler.
Agreement on this collection does not establish complete language coverage or
execution in a PS4 VM.

The complete release suites pass on Windows x64 and Linux x64 (static musl),
with all private PS4, Xbox 360 and PC corpora enabled and required. Logs are
`artifacts/ps4-full-windows-tests.log` and `artifacts/ps4-full-linux-tests.log`.
Formatting and Clippy with warnings denied pass. Standalone binaries are updated
in `artifacts/windows/hvk-tool.exe` and `artifacts/linux/hvk-tool` with sibling
SHA256SUMS files. Full-width literal smoke proof is recorded in
`artifacts/ps4-integer-smoke/proof.json`.
