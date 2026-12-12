# hvk-tool

Native Rust CLI for T6 PC x86/x64, Xbox 360 (Xenon), PS3, Wii U, PS4 (Orbis), and PS5 HavokScript on Windows and Linux.

[T7 PC format 14](docs/t7-pc.md) supports lossless raw and editable/checked
assembly, native source compilation and byte-verified source recovery with
`--target t7-pc`. The supplied shipping corpus passes exact roundtrips; see the
linked status table and reproduction instructions.

[T7 PS4](docs/t7-ps4.md) is selected with `--target t7-ps4` and shares the
T7 instruction set and format-14 layout.

[T8 PC](docs/t8-pc.md) and [T8 PS4](docs/t8-ps4.md) support explicit
`--target t8-pc` / `--target t8-ps4` selection, including exact 64-bit XHash
constants, native compilation and byte-verified source recovery. The PS4 corpus
passes all 4,087 unique source roundtrips with an external identifier dictionary;
the self-contained baseline is 4,079/4,087. All 4,793 PC file occurrences pass
exact roundtrips with that dictionary. See the target reports for corpus
verification commands and dictionary requirements.

Native compilation, checked bytecode I/O and versioned lossless assembly/
disassembly work. The compiler reproduces scoreboard_target.luac byte for byte
and matches 144 C-generated test chunks. Native decompilation supports closures,
upvalues, mixed Boolean expressions, conditionals, for loops and while/repeat loops. It requires
byte-identical recompilation
before emitting source. All 1,170 compiled chunks in the supplied full PC dump pass
byte-for-byte decompile/compile roundtrips. Runtime never
falls back to C or C#.

All 369 available original game chunks also compile exactly and pass raw and
editable assembly roundtrips. See the [corpus report](docs/t6-lui-corpus.md).
The native [decompiler analysis](docs/decompiler.md) now matches the pinned C#
engine across those 369 chunks; native source recovery currently passes 1,170/1,170
in the expanded PC dump,
including the private scoreboard target.

All 309 [generated stress inputs](docs/compiler-coverage.md) and all 144 C golden
chunks also pass exact decompiler round trips. See [decompiler status](docs/decompiler.md)
for independent compiler checks and the limits of this measured corpus.

## Releases

Pushing a version tag such as `v1.0.0` runs the release workflow. The tag must
match the package version in `Cargo.toml` and `Cargo.lock`. Windows x64
(static CRT) and Linux x64/ARM64 (static musl) must pass formatting, Clippy, public
fixture tests and executable version checks before publication.

The GitHub release includes a Windows `.zip`, Linux x64 and ARM64 `.tar.gz`
archives, and `SHA256SUMS`.
Archives include the executable, README, documentation and license notices. Private game
fixtures and reference compilers are excluded. Public CI does not repeat the
private corpus checks documented above.

To release a new version, update the package and lockfile versions, commit,
then create an annotated `v<version>` tag on that commit and push the commit
and tag. The workflow uses the repository's `GITHUB_TOKEN` to publish after
all three builds succeed.

## Build and use

Install Rust through rustup; the repository pins the toolchain.

~~~text
cargo build --release --locked
cargo run -- disassemble input.luac -o output.hvka
cargo run -- assemble output.hvka -o restored.luac
cargo run -- disassemble input.luac --editable -o editable.hvka
cargo run -- assemble editable.hvka --check -o edited.luac
cargo run -- compile simple.lua --chunk-path ui/test.lua -o simple.luac
cargo run -- decompile simple.luac --chunk-path ui/test.lua -o recovered.lua
~~~

Stripped T6 format 13 is supported for PC x86/x64 (little endian), Xbox 360,
PS3 and Wii U (PowerPC, big endian), and PS4/PS5 (x64, little endian). PC64, PS4 and PS5
use 64-bit size/address fields and 32-bit instructions/numbers. Select `--target t6-xbox360`,
`--target t6-ps3`, `--target t6-wiiu`, `--target t6-ps4`, `--target t6-pc64`, or `--target t6-ps5`;
`t6-pc` (x86) remains the default.
Host architecture does not affect the bytecode profile. Existing output requires --force.
Editable output uses R/K/U/P operands and automatic code alignment; default
disassembly preserves explicit padding bytes. See [assembly](docs/assembly.md).

Xbox 360 examples (the dumped binaries may have a `.lua` extension):

~~~text
hvk-tool --target t6-xbox360 decompile compiled.lua --chunk-path ui/test.lua -o recovered.lua
hvk-tool --target t6-xbox360 compile recovered.lua --chunk-path ui/test.lua -o rebuilt.lua
hvk-tool --target t6-xbox360 disassemble compiled.lua -o script.hvka
hvk-tool --target t6-xbox360 assemble script.hvka --check -o restored.lua
~~~

All 1,033 supplied Xbox 360 chunks pass exact codec, assembly, and native
source recovery/recompilation checks. See [Xbox 360 verification](docs/xbox360.md).

PS4 uses the same commands with `--target t6-ps4`:

~~~text
hvk-tool --target t6-ps4 decompile compiled.lua --chunk-path ui/example.lua -o recovered.lua
hvk-tool --target t6-ps4 compile recovered.lua --chunk-path ui/example.lua -o rebuilt.lua
~~~

All 324 supplied PS4 chunks pass exact binary, raw/editable assembly and native
source recovery/recompilation checks, and independent C `orbis` compilation.
See [PS4 verification](docs/ps4.md).

PS3 uses `--target t6-ps3` for all four commands. All 1,033 supplied PS3
chunks pass exact binary, raw/editable assembly and decompile/recompile checks.
Their recovered sources also match the independent C compiler's `ps3` target.
PS3, Wii U and Xbox 360 share a header; the explicit target preserves their identities.
See [PS3 verification](docs/ps3.md).

Wii U uses `--target t6-wiiu` for all four commands. All 1,129 supplied Wii U
chunks pass exact binary, raw/editable assembly and decompile/recompile checks.
Their recovered sources also match the independent C compiler's `wiiu` target.
See [Wii U verification](docs/wiiu.md).

PC x64 uses `--target t6-pc64` for all four commands. All 1,169 supplied
Microsoft Store chunks pass exact binary, raw/editable assembly and native
source recovery/recompilation checks, plus independent C Windows x64 compilation.
It shares its wire format with PS4, while retaining a separate target identity.
See [PC64 verification](docs/pc64.md).

PS5 uses `--target t6-ps5` for all four commands. See [PS5 verification](docs/ps5.md)
for the supplied 1,034-chunk corpus and the shared PS4/PC64 wire layout.

Linux ARM64 builds support Raspberry Pi 3B+ with a 64-bit OS. See
[ARM64 build and Pi instructions](docs/linux-arm64.md). The executable host
architecture does not change the selected T6 bytecode target.

## Verify

Development-only [DLL coverage and stress testing](docs/compiler-coverage.md)
measures the reference compiler separately from bytecode comparisons.

~~~text
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -- --show-output
~~~

Original game fixtures are private local inputs excluded from Git. Copy
scoreboard_target.luac and scoreboard.lua to tests/fixtures/scoreboard,
matching its manifest. Require the private tests in PowerShell:

~~~powershell
$env:HVK_REQUIRE_SCOREBOARD = '1'
cargo test --locked --test scoreboard_e2e
~~~

Absent private fixtures are explicitly reported and tests return early unless
that variable is set. Present fixtures always have their identity checked.
Use `-- --show-output` to see `SKIP:` messages for optional checks; Cargo otherwise
captures output from passing tests and counts their early returns as passed.
Messages also identify skipped comparisons inside tests that still perform
native checks. Configured fixture paths must be valid. Public CI shows this
output, verifies 39 pinned C-reference hashes, and generates and requires all
309 stress cases on Windows and Linux.
See [stack limits and fuzzing](docs/fuzzing.md) for isolated 1 MiB stack tests
and the coverage-guided fuzz targets.

On this Windows development machine, verify the pinned sibling C and C#
references with the development-only script:

~~~powershell
.\tools\verify-references.ps1
~~~

It builds the pinned dedicated C# T6 engine in an isolated harness and checks
fresh/supplied scoreboard source through the C compiler, writing ignored
.references output. These are test tools, not runtime dependencies.

For Linux tests using Docker, replace ABSOLUTE_PROJECT_PATH:

~~~text
docker run --rm --mount type=bind,source=ABSOLUTE_PROJECT_PATH,target=/work --mount type=volume,source=hvk-tool-linux-target,target=/target --mount type=volume,source=hvk-tool-linux-cargo,target=/usr/local/cargo -w /work -e CARGO_TARGET_DIR=/target -e HVK_REQUIRE_SCOREBOARD=1 rust:1.100-slim cargo test --locked
~~~

See [status](docs/status.md), [assembly](docs/assembly.md) and the full
[historical implementation plan](HVK-TOOL-IMPLEMENTATION-PLAN.md).

Compiler differential checks with the local reference:

~~~powershell
$env:HVK_HKSC = (Resolve-Path ../hksc/build/windows/hksc.exe).Path
$env:HVK_REQUIRE_SCOREBOARD = '1'
cargo test --locked
~~~

These export ignored golden files under artifacts/golden. Set HVK_GOLDEN_DIR
to that directory to compare native results without running C (including on
Linux). The comparison uses logical path test.lua for those golden cases.
Enable hi/hl integer literal extensions with compile --integer-literals.
See [compiler behavior](docs/compiler.md) for compatibility and limits.

Portable static Linux builds use the included development Dockerfile:

~~~text
docker build -f tools/Dockerfile.linux -t hvk-tool-linux-build:local .
~~~

Run cargo build --release --locked --target x86_64-unknown-linux-musl inside
that image with this project mounted at /work. Windows builds statically link
the C runtime via .cargo/config.toml. C and C# reference engines are not part
of either executable.

Development checks cover the unpublished Cargo tools package as well:

~~~text
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
~~~

Default builds select `hvk-tool`. Build the optional Windows x64 DLL harness
with `cargo build --release --locked -p hvk-dev-tools --bin havok-dll-compiler`; see the
[DLL harness documentation](docs/havok-dll-oracle.md) for invocation details.

The separate [T8 hash-name research tool](docs/t8-hash-search.md) supports
CPU and optional OpenCL GPU candidate searches. Its plain-text results can
be supplied to `decompile --hash-names` without relaxing exact byte verification.
