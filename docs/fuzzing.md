# Stack limits and fuzzing

`cargo test --locked --test stack_limits` starts isolated subprocesses, each
running compilation, assembly or decompilation from a 1 MiB thread stack.
The cases cover accepted shallow programs, expression and function nesting
around the 128-depth limit, and directly assembled prototype trees at depths
127, 128 and 129. Stack overflow aborts fail the parent test. The ignored
`stack_child` test is an implementation detail invoked by the parent.

Recursive source parsing, compilation, assembly and decompiler entry points
reserve a 16 MiB worker stack. Nested entry points reuse that worker. This
keeps their supported nesting independent of Windows' default 1 MiB stack;
existing depth, byte and work budgets remain in effect. Worker creation errors
return diagnostics and panics propagate. Each top-level call incurs thread
creation/join overhead. This is not a guarantee for arbitrarily small stacks,
or for directly manipulating deeply nested public ASTs outside these entry
points.

## Coverage-guided campaigns

The independent `fuzz/` Cargo package uses cargo-fuzz/libFuzzer with
AddressSanitizer. Its C++ development dependency is confined to fuzzing;
the distributed application remains native Rust. Nightly Rust and a C++
compiler are needed; Linux is the primary fuzzing host. See the
[Rust Fuzz Book setup](https://rust-fuzz.github.io/book/cargo-fuzz/setup.html).

```sh
rustup toolchain install nightly-2026-12-07 --profile minimal
cargo +nightly-2026-12-07 install cargo-fuzz --version 0.13.2 --locked
cargo run --locked --example fuzz_seeds
cargo +nightly-2026-12-07 fuzz run bytecode -- -max_total_time=120 -timeout=10 -rss_limit_mb=2048 -max_len=16384
cargo +nightly-2026-12-07 fuzz run assembly -- -max_total_time=120 -timeout=10 -rss_limit_mb=2048 -max_len=16384
cargo +nightly-2026-12-07 fuzz run source -- -max_total_time=120 -timeout=10 -rss_limit_mb=2048 -max_len=16384
```

Seeds are generated solely from inline, public Lua examples. They cover the
three wire profiles (LE32, BE32, LE64), raw/editable assembly, control flow,
tables, methods and closures, plus T7 bitwise syntax, folding and format-14
chunks. The source harness compiles each input for both T6 PC and T7 PC.
Private game assets are never used by this
workflow. Corpus, build, coverage and crash directories are ignored by Git.

The bytecode target checks lossless read/write and raw assembly round trips,
then exercises analysis and recovery. Assembly checks decoding and binary
round trips for accepted text, and parity with checked assembly when accepted. Source drives parsing/codegen and recovery.
Successful decompilation must recompile exactly; unsupported recovery may
return an error. No panic is caught or suppressed by the harnesses.

Pull requests replay the restored corpus and generated public seeds with
`-runs=0 -seed=1`; they do not explore new mutations or save corpus caches.
Master changes explore for two minutes per target; weekly runs explore for
15 minutes and minimize restored corpora with `cargo fuzz cmin` first. Only
successful master runs save corpus caches. The pinned cargo-fuzz binary is
cached separately to avoid rebuilding it for every matrix job. Failed jobs
upload reproducer artifacts. Reproduce an input with:

```sh
cargo +nightly-2026-12-07 fuzz run bytecode fuzz/artifacts/bytecode/crash-REPLACE
```

Minimize failures with `cargo +nightly-2026-12-07 fuzz tmin bytecode PATH`, fix the cause,
and add a small ordinary regression before resuming the campaign. Successful
bounded runs are evidence for those inputs and budgets, not full code/path
coverage or a universal safety proof. Independent compiler hashes and private
corpus gates remain necessary to establish bytecode accuracy.

The subprocess stack test uses a 1 MiB caller stack in debug and release builds.
It asserts shape-specific compile boundaries, exact recovery for supported deep
compiler fixtures and explicit diagnostics for deeper unsupported recovery.
Release checks do not reproduce debug frame sizes; the Windows/Linux
`generated-fixtures` CI jobs run debug tests to cover the original overflow.
Static and release CI jobs also expose optional-fixture `SKIP:` messages.
The optional batch worker-stack API remains a future performance consideration;
this review follow-up does not change the public processing-stack interface.
