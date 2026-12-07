# T6 PS3

> Paths under `artifacts/` describe local development outputs. They are ignored
> by Git and are not included in release archives; regenerate them using the
> documented tools and your own reference inputs.

Use `--target t6-ps3` for compile, decompile, disassemble and assemble.
The PS3 profile is big-endian PowerPC with 32-bit serialized size/address fields,
32-bit instruction words and float32 numbers. It is independent of the host
executable architecture.

The supplied `PS3_SHIP` collection contains 1,033 compiled `.lua` files organized
by fastfile. Every file has header `1b4c7561510d0004040404000000`, identical to
Xbox 360. Existing code generation and big-endian serialization handle the
observed layout; no source-recovery shortcuts are needed. All 1,033 original
PS3 targets pass codec, raw/editable assembly, and native decompile/recompile
with whole-file byte equality. Of the shared paths in the supplied PS3 and
Xbox 360 collections, 1,010 files are identical and 23 differ.

## Platform identity

The header cannot distinguish PS3, Wii U and Xbox 360. `bytecode::read` retains its
existing behavior of labeling the shared big-endian format `Target::Xbox360`.
Call `bytecode::read_for_target(bytes, Target::Ps3)` when PS3 identity is known;
it validates the selected header and preserves that target in the chunk.
The CLI uses its explicit target for binary input. `.hvk 1 t6-ps3` retains the
identity through assembly parsing, including automatic padding normalization.
Xbox 360 and Wii U binaries are also structurally compatible with this profile; selecting
a platform is not evidence of which console originally supplied the bytes.

```powershell
hvk-tool --target t6-ps3 decompile compiled.lua --chunk-path ui/example.lua -o recovered.lua
hvk-tool --target t6-ps3 compile recovered.lua --chunk-path ui/example.lua -o rebuilt.lua
hvk-tool --target t6-ps3 disassemble compiled.lua --editable -o script.hvka
hvk-tool --target t6-ps3 assemble script.hvka --check -o restored.lua
```

Logical chunk paths omit the fastfile directory. Source recovery requires the
correct main hash and exact native recompilation using the PS3 target profile.

## Verification

`tests/fixtures/ps3/manifest.tsv` pins original game SHA-256 hashes and paths.
Private game files and recovered sources are excluded from Git. The suite also
checks an independent hand-authored big-endian fixture, shared-header behavior,
explicit target rejection for PC/PS4, all CLI commands, and output protection.

```powershell
$env:HVK_PS3_ROOT = 'C:/path/to/PS3_SHIP'
$env:HVK_REQUIRE_PS3 = '1'
cargo test --release --locked --test ps3
python tools/verify-console.py --target t6-ps3 --root $env:HVK_PS3_ROOT --native artifacts/windows/hvk-tool.exe --c-compiler ../hksc/build/windows/hksc.exe --output artifacts/ps3-c-oracle --jobs 4
```

The verifier independently compiles each recovered source using the pinned C
reference's `-mps3` target and compares the complete result to the original PS3
bytes. Its output directory must be new. Reports include executable, verifier,
manifest, recovered-source and output hashes plus per-case command logs.
These tests measure the supplied collection; they do not establish complete
language coverage or execution on a PS3 VM.

All 1,033 independent C outputs match their original PS3 targets. The local
report is `artifacts/ps3-c-oracle/report.json`; its native executable hash matches
the refreshed Windows release binary. Complete release suites pass on Windows
x64 and Linux x64 (static musl), with all private PS3, Xbox 360, PS4 and PC
corpora enabled and required. Logs are `artifacts/ps3-full-windows-tests.log`
and `artifacts/ps3-full-linux-tests.log`. Formatting, Clippy with warnings denied,
and documentation generation with warnings denied also pass.
Updated standalone binaries are `artifacts/windows/hvk-tool.exe` and
`artifacts/linux/hvk-tool`, with sibling SHA256SUMS files.
