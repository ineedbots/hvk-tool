# Testing

## Test environment variables

Set these variables before invoking Cargo. Configured platform tests check every
manifest entry and fail on missing or changed files. Cargo marks unconfigured
platform corpora ignored. Setting a paired requirement flag to `1` enables the
test even when the root is missing, so the missing input fails the run.

| Input | Required flag | Test target or purpose |
| --- | --- | --- |
| `tests/fixtures/scoreboard/scoreboard.lua` and `scoreboard_target.luac` | `HVK_REQUIRE_SCOREBOARD` | `scoreboard_e2e`, parser, scope, differential and analysis checks |
| `HVK_HKSC` | — | `compiler_differential`, executable for live T6 C comparisons |
| `HVK_LITERAL_REFERENCE` | — | `codegen` and `literals`, C bytecode for `return 0.7, .5, 1e-2, 0x151` with logical path `artifacts/literals/input.lua` |
| `HVK_GOLDEN_DIR` | `HVK_REQUIRE_DECOMPILER_GOLDENS` | `compiler_differential` and `decompiler_goldens`, 144 generated C fixtures |
| `HVK_DECOMPILER_STRESS_ROOT` | `HVK_REQUIRE_DECOMPILER_STRESS` | `decompiler_stress`, generated Lua stress sources |
| `HVK_DUMP_ROOT` | — | `disassembler` and `decompiler_analysis`, T6 zone dump |
| `HVK_DECOMPILER_ORACLE` | — | `decompiler_analysis`, C# traces for `HVK_DUMP_ROOT` |
| `HVK_DECOMPILER_GAME_ROOT` | — | `decompiler_closures`, 369 T6 PC chunks |
| `HVK_DECOMPILER_FULL_PC_ROOT` | — | `decompiler_closures`, 1,170 T6 PC chunks |
| `HVK_XBOX360_ROOT` | `HVK_REQUIRE_XBOX360` | `xbox360` |
| `HVK_PS3_ROOT` | `HVK_REQUIRE_PS3` | `ps3` |
| `HVK_WIIU_ROOT` | `HVK_REQUIRE_WIIU` | `wiiu` |
| `HVK_PS4_ROOT` | `HVK_REQUIRE_PS4` | `ps4` |
| `HVK_PC64_ROOT` | `HVK_REQUIRE_PC64` | `pc64` |
| `HVK_PS5_ROOT` | `HVK_REQUIRE_PS5` | `ps5` |
| `HVK_T7_PC_FASTFILES_ROOT` | `HVK_REQUIRE_T7_PC_FASTFILES` | `t7_fastfiles` |
| `HVK_T7_PS4_ROOT` | `HVK_REQUIRE_T7_PS4` | `t7_ps4`, both strides |
| `HVK_T8_PC_ROOT` | `HVK_REQUIRE_T8_PC` | `t8_pc` |
| `HVK_T8_PS4_ROOT` | `HVK_REQUIRE_T8_PS4` | `t8_ps4` |
| `HVK_T8_HASH_NAMES` | — | `t8_pc` and `t8_ps4`, optional identifier dictionary |
| `HVK_STACK_CASE` | — | `stack_limits`, set internally by the subprocess driver |

Use `-- --show-output` to see optional comparisons that print `SKIP:`, including
checks within a test that also exercises public inputs.

## Reproduce the stress gate

~~~powershell
python tools/generate-havok-stress.py --output artifacts/local-stress
$env:HVK_DECOMPILER_STRESS_ROOT = 'artifacts/local-stress'
$env:HVK_REQUIRE_DECOMPILER_STRESS = '1'
cargo test --locked --test decompiler_stress
~~~

## T6 reference checks

On a Windows machine with sibling `../hksc` and `../CoDLuaDecompiler` checkouts,
run `.\tools\verify-references.ps1` to build the pinned C# engine in isolation
and check the scoreboard with the C compiler. Supply the private scoreboard files
matching the fixture manifest before requiring them.

~~~powershell
$env:HVK_HKSC = (Resolve-Path ../hksc/build/windows/hksc.exe).Path
$env:HVK_REQUIRE_SCOREBOARD = '1'
cargo test --locked -- --show-output
~~~

The differential tests export files to `artifacts/golden`. Set `HVK_GOLDEN_DIR`
to that directory to compare results without running C. The inline C hashes
and generation commands are documented in the
[fixture notes](../tests/fixtures/compiler-reference.md).

Build the optional [Windows x64 DLL harness](havok-dll-oracle.md) with
`cargo build --release --locked -p hvk-dev-tools --bin havok-dll-compiler`.

The separate [T7 dedicated-server oracle](t7-game-oracle.md) builds with
`cargo build --release --locked -p hvk-dev-tools --bin t7-game-compiler`.
`tools/verify-t7-game.py` compares authored sources and recovered source with
the pinned game compiler. Public `t7_oracle` tests need no private image.

The [T6 PC multiplayer oracle](t6-game-oracle.md) builds separately for
`i686-pc-windows-msvc`. The shared `tools/verify-game-compiler.py --target t6-pc`
runner checks both compilation and recovered-source compilation. Public
`t6_game_oracle` fingerprints require no game image.

The [T8 PC oracle](t8-game-oracle.md) builds as `t8-game-compiler` for Windows
x64 and uses the pinned unpacked game image. The shared runner accepts
`--target t8-pc` and records optional `--hash-map` input. Public
`t8_game_oracle` tests check 23 focused fingerprints without game files. The
optional `--boundary-probes` run deliberately exposes the require-256 oracle
abort and returns failure; it is separate from the valid-input suite.

## Linux x64 static build

~~~text
docker build -f tools/Dockerfile.linux -t hvk-tool-linux-build:local .
docker run --rm --mount type=bind,source=ABSOLUTE_PROJECT_PATH,target=/work -w /work hvk-tool-linux-build:local cargo build --release --locked --target x86_64-unknown-linux-musl
~~~

Replace `ABSOLUTE_PROJECT_PATH` with the absolute repository directory.
