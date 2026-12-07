# T6 Xbox 360 (Xenon)

> Paths under `artifacts/` describe local development outputs. They are ignored
> by Git and are not included in release archives; regenerate them using the
> documented tools and your own reference inputs.

The Xbox 360 target is `t6-xbox360`: PowerPC, big endian, 32-bit serialized
integers/addresses/instruction words and float32 numbers. This is a bytecode
target, independent of the host executable architecture. PC remains the default.

The supplied `XBOX_360_SHIP_2012_09_26` dump contains 1,033 compiled `.lua`
files. Every header is `1b4c7561510d0004040404000000`. The observed binary
layout matches the PC layout with big-endian scalar fields. Logical instruction
bits, constant tags, alignment, function hashes and code generation are shared.
The codec preserves the target in `Chunk.target`; assembly records it in its
`.hvk` directive. The public compiler entry point `compile_for_target` accepts
source, logical path, integer-literal option and `bytecode::Target`.

All 1,033 supplied targets pass native decompile/recompile with whole-file byte
equality. The regression suite also requires exact binary codec and raw
assembly round trips. Fixture identities are pinned in
`tests/fixtures/xbox360/manifest.tsv`; private game files are excluded from Git.
An independent hand-authored big-endian fixture checks instructions, numeric
payloads, UI64 byte order and hashes, including rejection of every truncation.

```powershell
$env:HVK_XBOX360_ROOT = 'C:\path\to\XBOX_360_SHIP_2012_09_26'
$env:HVK_REQUIRE_XBOX360 = '1'
cargo test --release --locked --test xbox360
```

The exact decompiler gate serializes the recompiled result for the input's
platform and compares every byte. It does not accept approximate recovery.
These results establish agreement on the supplied collection; they do not
establish complete language coverage or execution in an Xbox 360 VM. PS3 and Wii U share this binary layout and has an explicit `t6-ps3` identity; see
[PS3 verification](ps3.md) and [Wii U verification](wiiu.md). Other dialects remain outside this profile.

## Independent C verification

Every one of the 1,033 recovered sources was also compiled using the pinned C
reference's `-mxenon` target. All 1,033 outputs match the original Xbox 360 bytes.
This comparison uses original game bytes as the target, independently of Rust's
serialization. The reusable development verifier records fixture, executable,
script and recovered-source hashes, C output hashes, and per-case command logs:

```powershell
python tools/verify-console.py --root C:/path/to/XBOX_360_SHIP_2012_09_26 --native artifacts/windows/hvk-tool.exe --c-compiler ../hksc/build/windows/hksc.exe --output artifacts/xbox360-c-oracle --jobs 4
```

The output directory must be new. The local verification report is
`artifacts/xbox360-c-oracle-final/report.json`. The C compiler is a development oracle;
it is never invoked by the distributed CLI.

## Host regression checks

The complete release suites pass on Windows x64 and Linux x64 (static musl),
with the Xbox 360 fixtures and existing private PC corpora required: 1,170 full
PC chunks, 369 earlier game chunks, 144 C goldens, 309 stress cases and the
scoreboard fixture. Formatting and Clippy with warnings denied also pass.
Local logs are `artifacts/xbox360-full-windows-tests.log`,
`artifacts/xbox360-full-linux-tests.log` and `artifacts/xbox360-tests.log`.
Updated standalone binaries are in `artifacts/windows/hvk-tool.exe` and
`artifacts/linux/hvk-tool`, with sibling SHA256SUMS files.
