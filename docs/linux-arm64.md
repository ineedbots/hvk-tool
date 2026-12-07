# Linux ARM64 and Raspberry Pi 3B+

> Paths under `artifacts/` describe local development outputs. They are ignored
> by Git and are not included in release archives; regenerate them using the
> documented tools and your own reference inputs.

The Linux ARM64 executable targets `aarch64-unknown-linux-musl`, with a static
musl runtime and the generic ARMv8-A instruction set. No Pi-specific build or
Rust installation is needed to run it. The Pi 3B+ has a
[64-bit Cortex-A53 processor](https://www.raspberrypi.com/products/raspberry-pi-3-model-b-plus/).
Use a 64-bit Linux OS; this executable does not target 32-bit Raspberry Pi OS.

On the Pi, check:

```sh
uname -m          # aarch64
getconf LONG_BIT  # 64
```

Copy `artifacts/linux-arm64/hvk-tool` to the Pi, then run:

```sh
chmod +x hvk-tool
./hvk-tool --version
./hvk-tool --help
./hvk-tool --target t6-pc decompile compiled.lua --chunk-path ui/example.lua -o recovered.lua
```

The host CPU is separate from the bytecode target. All seven T6 platform
profiles remain available; PC x86 remains the default on an ARM64 host.

Release archives use the name
`hvk-tool-v<version>-aarch64-unknown-linux-musl.tar.gz`. Extract the archive,
enter its directory, and run `./hvk-tool`. Archives include documentation,
licenses and notices; release checksums cover the archives.

## Build on ARM64 Linux

Install the pinned Rust toolchain and musl tools, then:

```sh
sudo apt-get update
sudo apt-get install -y musl-tools
rustup target add aarch64-unknown-linux-musl --toolchain 1.100.0
cargo test --release --locked --target aarch64-unknown-linux-musl
cargo build --release --locked --target aarch64-unknown-linux-musl
./target/aarch64-unknown-linux-musl/release/hvk-tool --version
```

GitHub CI and tagged releases use the native `ubuntu-24.04-arm`
[hosted runner](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).
ARM64 must pass its tests before a release is published.

## Cross-build on x86_64 with Docker

The included Dockerfile uses the pinned x86_64 Rust compiler, its ARM64 musl
standard library and bundled LLVM linker. The `.dockerignore` restricts the build
context to Dockerfiles; sources, private fixtures and generated artifacts are
mounted only when explicitly running the container. QEMU executes tests with a Cortex-A53
CPU model. This works for the current pure Rust dependency tree. Adding C build
dependencies may require an ARM64 C cross compiler.

```sh
docker build -f tools/Dockerfile.linux-arm64 -t hvk-tool-linux-arm64-build:local .
docker run --rm --mount "type=bind,source=ABSOLUTE_PROJECT_PATH,target=/work" --mount type=volume,source=hvk-tool-linux-arm64-target,target=/target -e CARGO_TARGET_DIR=/target hvk-tool-linux-arm64-build:local cargo test --release --locked --target aarch64-unknown-linux-musl
docker run --rm --mount "type=bind,source=ABSOLUTE_PROJECT_PATH,target=/work" --mount type=volume,source=hvk-tool-linux-arm64-target,target=/target -e CARGO_TARGET_DIR=/target hvk-tool-linux-arm64-build:local bash -c 'cargo build --release --locked --target aarch64-unknown-linux-musl && mkdir -p artifacts/linux-arm64 && cp /target/aarch64-unknown-linux-musl/release/hvk-tool artifacts/linux-arm64/hvk-tool'
```

CLI tests spawn the ARM64 executable as a child process, so the Docker host
also needs ARM64 binfmt support. Docker Desktop supplies it. Execution under
QEMU verifies the build and bytecode operations, but does not measure performance
or prove execution on physical Raspberry Pi hardware.

## Local verification

The static ARM64 binary passes the public release suite and doctest under QEMU
Cortex-A53 emulation, with the private scoreboard, all 144 C golden chunks and
all 309 generated stress cases required. ELF inspection confirms AArch64 with
no interpreter or dynamic segment. The log is
`artifacts/arm64-final-tests.log`. This run does not include the seven full game
corpora. Workflow validation also passes with actionlint.

Local outputs are `artifacts/linux-arm64/hvk-tool`,
`artifacts/linux-arm64/hvk-tool-v1.0.0-aarch64-unknown-linux-musl.tar.gz`, and
`artifacts/linux-arm64/SHA256SUMS`. The existing `v1.0.0` tag is unchanged;
release workflow changes apply to a future tag containing them.
