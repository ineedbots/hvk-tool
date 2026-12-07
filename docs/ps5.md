# T6 PS5

> Paths under `artifacts/` describe local development outputs. They are ignored
> by Git and are not included in release archives; regenerate them using the
> documented tools and your own reference inputs.

Use `--target t6-ps5` for compile, decompile, disassemble and assemble.
The supplied PS5 collection contains 1,034 compiled `.lua` files organized by
fastfile. All have header `1b4c7561510d0104080404000000`: stripped format 13,
little endian, 64-bit size/address fields, 32-bit instructions and float32 numbers.
Instruction counts, constant-string lengths and lightuserdata use 64 bits;
type-name lengths, register metadata, constant/child counts and hashes use 32 bits.
Code is aligned to four bytes.

The observed wire format matches PS4 and PC64. `Target::Ps5` retains a separate
platform identity using the shared codec and compiler layout. Binary headers
cannot distinguish these platforms. `bytecode::read` retains its existing PS4
label; `bytecode::read_for_target(bytes, Target::Ps5)` validates the compatible
header and retains PS5 identity. Assembly preserves `.hvk 1 t6-ps5`.
PC x86 remains the default regardless of host architecture.

```powershell
hvk-tool --target t6-ps5 decompile compiled.lua --chunk-path ui/example.lua -o recovered.lua
hvk-tool --target t6-ps5 compile recovered.lua --chunk-path ui/example.lua -o rebuilt.lua
hvk-tool --target t6-ps5 disassemble compiled.lua --editable -o script.hvka
hvk-tool --target t6-ps5 assemble script.hvka --check -o restored.lua
```

Logical chunk paths omit the fastfile directory and must match the original
source identity. The decompiler emits source only after native recompilation
matches the complete input bytes. All operations run in native Rust.

## Verification

All 1,034 originals pass exact codec, raw/editable assembly and native
decompile/recompile checks. The manifest in `tests/fixtures/ps5/manifest.tsv`
pins original paths and SHA-256 hashes; proprietary assets stay outside Git.
Six tests also cover an independent mixed-width binary, every truncation,
64-bit lightuserdata, oversized counts, platform identity and CLI commands.

All 1,034 recovered sources independently compile to the original bytes using
the pinned C reference's `-morbis` profile. This is a wire-compatible reference
check, not a claim that the reference has a PS5-specific backend. The verifier
records tool, manifest, source and output hashes in
`artifacts/ps5-c-oracle-final/report.json`, with per-case command logs.

```powershell
$env:HVK_PS5_ROOT = 'C:/path/to/PS5'
$env:HVK_REQUIRE_PS5 = '1'
cargo test --release --locked --test ps5
python tools/verify-console.py --target t6-ps5 --root $env:HVK_PS5_ROOT --native artifacts/windows/hvk-tool.exe --c-compiler ../hksc/build/windows/hksc.exe --output artifacts/ps5-c-oracle-new --jobs 4
```

These results establish byte equality for the supplied collection. They do not
establish complete language coverage or execution correctness inside the game.

Complete Windows x64 and Linux x64 static-musl release suites pass with all seven
platform corpora enabled, plus the private scoreboard, C goldens and generated
stress cases. Logs are `artifacts/ps5-full-windows-tests.log` and
`artifacts/ps5-full-linux-tests.log`. Formatting, Clippy and API documentation
checks pass with warnings denied. Refreshed binaries are
`artifacts/windows/hvk-tool.exe` and `artifacts/linux/hvk-tool`, with sibling
SHA256SUMS files. PC x86 and PS4 regressions use their previously hash-verified
private mirrors; PS5 tests read the supplied original dump directly.

## Reverification input mirror

During the 2026-12-07 issue review, the external PS5 dump no longer contained
all pinned input paths. A local ignored mirror at
`artifacts/ps5-verified-inputs` was restored from the previous independent
C-oracle output files. Every one of the 1,034 restored bytecode files matches
its original manifest SHA-256. The mirror's `provenance.json` records the
manifest and previous report hashes. This supplies identical test inputs
without modifying the external dump directory or changing expected hashes.
