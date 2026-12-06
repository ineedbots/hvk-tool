# hvk-tool

Native Rust CLI for T6 PC HavokScript on Windows and Linux.

Working now: checked bytecode reader/writer, exact T6 function hashes, and
experimental lossless disassembly/assembly. Native compilation currently supports
only empty chunks and returns of numeric/string literals. Other expressions and
statements fail explicitly. Native decompilation is not implemented yet.
Runtime never falls back to C or C#.

## Build and use

Install Rust through rustup; the repository pins the toolchain.

~~~text
cargo build --release --locked
cargo run -- disassemble input.luac -o output.hvka
cargo run -- assemble output.hvka -o restored.luac
cargo run -- compile simple.lua --chunk-path ui/test.lua -o simple.luac
~~~

Only stripped T6 PC format 13 is supported. Host architecture does not affect
the bytecode profile. Existing output requires --force.

## Verify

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
