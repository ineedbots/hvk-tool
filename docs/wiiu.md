# T6 Wii U

> Paths under `artifacts/` describe local development outputs. They are ignored
> by Git and are not included in release archives; regenerate them using the
> documented tools and your own reference inputs.

Select `--target t6-wiiu` for compile, decompile, disassemble and assemble.
The Wii U profile is big-endian PowerPC with 32-bit size/address fields,
32-bit instruction words and float32 numbers. Host executable architecture does
not affect the bytecode profile.

The supplied `WIIU_SHIP` dump contains 1,129 compiled `.lua` files organized by
fastfile. All use header `1b4c7561510d0004040404000000`, identical to PS3 and
Xbox 360. Existing code generation and big-endian serialization handle the
observed layout. All 1,129 targets pass exact codec, raw/editable assembly and
native source recovery/recompilation against their complete original bytes.
The native runtime has no dependency on the C reference or source lookup.

## Platform identity

The shared binary header cannot identify the originating console. The default
`bytecode::read` keeps labeling this shared profile `Target::Xbox360` for
compatibility. Use `bytecode::read_for_target(bytes, Target::WiiU)` when the
platform is known; the helper validates the matching header and retains that
identity. The CLI uses `--target t6-wiiu`, and `.hvk 1 t6-wiiu` preserves the
identity through raw and editable assembly. Matching PS3/Xbox 360 binaries are
wire-compatible; the explicit target is not proof of where bytes originated.

```powershell
hvk-tool --target t6-wiiu decompile compiled.lua --chunk-path ui/example.lua -o recovered.lua
hvk-tool --target t6-wiiu compile recovered.lua --chunk-path ui/example.lua -o rebuilt.lua
hvk-tool --target t6-wiiu disassemble compiled.lua --editable -o script.hvka
hvk-tool --target t6-wiiu assemble script.hvka --check -o restored.lua
```

The logical chunk path omits the fastfile directory and must match the original
main function hash. The decompiler emits source only after exact native
recompilation using the selected platform profile.

## Verification

`tests/fixtures/wiiu/manifest.tsv` pins all original SHA-256 hashes and paths.
Game assets and recovered sources are private ignored inputs. Tests also cover
a hand-authored big-endian fixture, ambiguous-header handling, rejection of
PC/PS4 target mismatches, all CLI commands and output protection.

```powershell
$env:HVK_WIIU_ROOT = 'C:/path/to/WIIU_SHIP'
$env:HVK_REQUIRE_WIIU = '1'
cargo test --release --locked --test wiiu
python tools/verify-console.py --target t6-wiiu --root $env:HVK_WIIU_ROOT --native artifacts/windows/hvk-tool.exe --c-compiler ../hksc/build/windows/hksc.exe --output artifacts/wiiu-c-oracle --jobs 4
```

The independent verifier compiles each recovered source with the pinned C
reference's `-mwiiu` target and compares every output byte with the original
Wii U chunk. The output directory must be new. Reports record executable,
verifier, manifest, source and output hashes with per-case command logs.
These results measure the supplied collection; they do not establish complete
language coverage or execution on a Wii U VM.

All 1,129 independent C outputs match the original Wii U targets. The local
report is `artifacts/wiiu-c-oracle/report.json`; its native executable hash
matches the refreshed Windows release binary. Complete release suites pass on
Windows x64 and Linux x64 (static musl), with all five platform corpora enabled
and required. Logs are `artifacts/wiiu-final-windows-tests.log` and
`artifacts/wiiu-final-linux-tests.log`. Formatting, Clippy with warnings denied,
and documentation generation with warnings denied pass.

The earlier PS4 dump location was empty during this run. PS4 regression inputs
were restored into `artifacts/ps4-verified-inputs` from archived C outputs,
checking all 324 files against the pinned original-game SHA-256 manifest.
The mirror records provenance; the original directory was not modified.
The full PC corpus likewise uses the previously hash-verified test mirror.

Standalone binaries are refreshed in `artifacts/windows/hvk-tool.exe` and
`artifacts/linux/hvk-tool`, with sibling SHA256SUMS files.
