# hvk-tool

Native Rust CLI for T6 PC HavokScript on Windows and Linux.

Native compilation, checked bytecode I/O and experimental lossless assembly/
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

All 309 [generated stress inputs](docs/compiler-coverage.md) also pass exact
decompiler round trips, with recovered sources independently checked by the C
compiler and patched HavokScript DLL. Broader golden cases still expose known
limitations; see [decompiler status](docs/decompiler.md).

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

Only stripped T6 PC format 13 is supported. Host architecture does not affect
the bytecode profile. Existing output requires --force.
Editable output uses R/K/U/P operands and automatic code alignment; default
disassembly preserves explicit padding bytes. See [assembly](docs/assembly.md).

## Verify

Development-only [DLL coverage and stress testing](docs/compiler-coverage.md)
measures the reference compiler separately from bytecode comparisons.

~~~text
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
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
Public generated-fixture tests run without game assets.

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
[implementation plan](HVK-TOOL-IMPLEMENTATION-PLAN.md).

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
