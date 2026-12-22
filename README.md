# hvk-tool

Native Rust compiler, decompiler, assembler and disassembler for stripped Black Ops II (T6),
Black Ops III (T7) and Black Ops 4 (T8) HavokScript on Windows and Linux.

By default, decompilation returns source only after native recompilation reproduces every input
byte. Use `--no-verify` to skip this check and return unverified recovered source.
Stripped names can have several valid spellings. The executable runs without
C, C# or a game runtime.

## Targets

| Game and platform | `--target` | Format / byte order / address width | Measured corpus | Report |
| --- | --- | --- | ---: | --- |
| T6 PC x86 (default) | `t6-pc` | 13 / LE / 32 | 1,170 | [PC](docs/decompiler.md) |
| T6 PC x64 | `t6-pc64` | 13 / LE / 64 | 1,169 | [PC64](docs/pc64.md) |
| T6 Xbox 360 | `t6-xbox360` | 13 / BE / 32 | 1,033 | [Xbox 360](docs/xbox360.md) |
| T6 PS3 | `t6-ps3` | 13 / BE / 32 | 1,033 | [PS3](docs/ps3.md) |
| T6 Wii U | `t6-wiiu` | 13 / BE / 32 | 1,129 | [Wii U](docs/wiiu.md) |
| T6 PS4 | `t6-ps4` | 13 / LE / 64 | 324 | [PS4](docs/ps4.md) |
| T6 PS5 | `t6-ps5` | 13 / LE / 64 | 1,034 | [PS5](docs/ps5.md) |
| T7 PC | `t7-pc` | 14 / LE / 64 | 3,788 unique | [PC](docs/t7-pc.md) |
| T7 PS4 | `t7-ps4` | 14 / LE / 64 | 3,569 unique | [PS4](docs/t7-ps4.md) |
| T7 PS4 stride-two hashes | `t7-ps4-hash2` | 14 / LE / 64 | 470 unique | [Hash selection](docs/t7-ps4.md) |
| T8 PC | `t8-pc` | 14 / LE / 64 | 4,793 occurrences | [PC](docs/t8-pc.md) |
| T8 PS4 | `t8-ps4` | 14 / LE / 64 | 4,087 unique | [PS4](docs/t8-ps4.md) |

All listed inputs passed exact round trips. T8 used an external `--hash-names`
dictionary. Without it, 4,079 PS4 chunks and 4,785 PC occurrences passed. Public CI excludes
private game assets. Local [T6 multiplayer](docs/t6-game-oracle.md),
[T7 dedicated-server](docs/t7-game-oracle.md) and [T8 PC](docs/t8-game-oracle.md)
compiler oracles verify newly authored sources independently. Broader build,
platform and coverage work remains tracked in [#22](https://github.com/ineedbots/hvk-tool/issues/22).

## Build and use

Other applications can use the Rust library or the [C-compatible interface](docs/c-api.md),
which provides shared/static libraries and a public C header.

Install Rust through rustup and run `cargo build --release --locked`. The repository
pins the toolchain. Run `hvk-tool` from `target/release` or put that directory on
your PATH. Linux ARM64 builds support a [Raspberry Pi 3B+ with a 64-bit OS](docs/linux-arm64.md).

| Command | Example | Options |
| --- | --- | --- |
| Compile | `hvk-tool compile input.lua --chunk-path ui/test.lua -o compiled.luac` | `--integer-literals` enables hexadecimal `hi` and `hl` |
| Decompile | `hvk-tool decompile compiled.luac --chunk-path ui/test.lua -o recovered.lua` | `--no-verify` skips final recompilation; T8 [display mappings](docs/decompiler.md#readable-t8-hashes) via [`--hash-map data/t8-hash-map.csv`](data/t8-hash-map.csv), numeric hashes via `--no-hash-map`, function identifiers via `--hash-names` |
| Disassemble | `hvk-tool disassemble compiled.luac -o script.hvka` | `--editable` uses symbolic operands and automatic alignment |
| Assemble | `hvk-tool assemble script.hvka -o restored.luac` | `--check` validates operands and control flow |

All commands default to `t6-pc`. Select the game's profile explicitly for other
targets, even when their [binary headers](docs/bytecode.md) match. Assembly
requires the same profile as the `.hvk` directive. Use `--force` to replace an
existing output. The CLI protects the input and dictionary paths.

Supply the original logical path without the fastfile directory or leading `@`.
Compiled assets may also end in `.lua`. For example, to recover a T8 PC file
and verify the same logical identity, run

~~~text
hvk-tool --target t8-pc decompile compiled.lua --chunk-path ui/example.lua --hash-names names.txt -o recovered.lua
hvk-tool --target t8-pc compile recovered.lua --chunk-path ui/example.lua -o rebuilt.lua
~~~

Use `--integer-literals` when recompiling recovered `hi` or `hl` values. See
[compilation](docs/compiler.md), [recovery limits](docs/decompiler.md),
[assembly](docs/assembly.md) and the optional [T8 hash search tool](docs/t8-hash-search.md).

## Verify

~~~text
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked -- --show-output
python tools/test-havok-coverage.py
~~~

Public tests check 39 inline sources against independent C hashes for T6 PC,
PS3 and PS4. CI generates and requires [309 stress inputs](docs/compiler-coverage.md).
See [testing and environment variables](docs/testing.md) for private corpus checks,
the scoreboard fixture and reference tools. See also [fuzzing](docs/fuzzing.md),
[the T6 LUI comparison](docs/t6-lui-corpus.md), [status](docs/status.md) and
the [historical plan](HVK-TOOL-IMPLEMENTATION-PLAN.md).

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
