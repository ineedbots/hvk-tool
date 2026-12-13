# T8 hash-name research tool

`t8-hash-search` is an optional development executable, separate from the
portable `hvk-tool` CLI. It inventories compiled T8 PC/PS4 chunks, extracts
candidate identifiers from chunk strings and reference text, and searches for
XHash preimages. It does not generate approximate Lua or change bytecode.

## Build

```text
cargo build --release -p hvk-dev-tools --bin t8-hash-search
cargo build --release -p hvk-dev-tools --bin t8-hash-search --features gpu
target/release/t8-hash-search devices
```

The first command builds the CPU version. The second adds the OpenCL backend.
On Windows use `.exe`; on Linux the same commands work without that suffix.
The GPU version dynamically loads the system OpenCL runtime and compiles the
included OpenCL C 1.2 kernel through the installed GPU driver. It needs no CUDA
toolkit or OpenCL SDK at build time. Missing runtimes/devices produce errors;
requesting GPU search never silently falls back to the CPU. `hvk-tool` itself
does not depend on OpenCL and its normal release builds are unaffected.

## Inventory and candidates

```text
target/release/t8-hash-search inventory path/to/compiled/file.lua another/file.lua --text path/to/reference/sources --output artifacts/hash-inventory
```

Input directories are scanned recursively for `.lua`/`.luac` compiled chunks.
Every selected chunk must decode as T8 PS4. Repeat `--text` for additional
source or dictionary files/directories. Text-directory scanning includes Lua,
CSV, TSV, TXT, GSC, CSC, C/C++ headers/sources and Markdown. Candidates are
ASCII identifier tokens; underscores are retained. Text from hash CSV files
is only a source of guesses: all hashes are recomputed independently.

The output directory must not already exist. It contains:

| File | Content |
|---|---|
| `targets.txt` | Every distinct XHash constant in the selected chunks |
| `hashes.tsv` | Hash, input file, prototype path, constant index |
| `functions.tsv` | Prototype paths, debug-name hashes and parameter counts |
| `names.txt` | Complete candidate identifiers extracted from strings/text |
| `words.txt` | Most frequent camel-case/underscore component words, lowercased |

`--word-limit` defaults to 512. **Targets are a superset of unresolved function
keys**, including ordinary data hashes and already-known names. A match count
does not count repaired files. Prototype references cover nested functions
even when source recovery stops at an earlier failure. These files do not
claim a static pairing between every table key and a function-name hash.

For a wider dictionary, inventory the full corpus separately and search its
`names.txt`/`words.txt` against the problematic files' `targets.txt`.

## Bounded search

```text
target/release/t8-hash-search search --targets artifacts/hash-inventory/targets.txt --names artifacts/hash-inventory/names.txt --words artifacts/hash-inventory/words.txt --parts 3 --backend gpu --device NVIDIA --limit 134217728 --output artifacts/found-names.txt
```

`--names` tests complete names on the CPU. `--words` generates combinations;
choose `--backend cpu` or `gpu`. Supply either or both inputs. The GPU
generates combinations and hashes them on the device; the CPU only receives
matching combination indices and independently reconstructs/verifies them.

| Option | Meaning |
|---|---|
| `--parts` | Exactly 1–8 words per combination, default 2 |
| `--prefix`, `--suffix` | Fixed identifier text surrounding each combination |
| `--separator` | Fixed text between words, default empty; `_` is supported |
| `--start` | First combination index, default 0 |
| `--limit` | Maximum combinations to test, default 100,000,000 |
| `--device` | Case-insensitive GPU-name substring, GPU backend only |
| `--batch` | Candidates per GPU dispatch, default 1,048,576, maximum 16,777,216 |

Words are lowercased, deduplicated and sorted. Indexing is base word-count,
with the last word changing fastest. The search space is word-count raised
to `parts`; arithmetic overflow is rejected. The requested range is clamped
to that space. Reuse the identical word file and pattern and set `--start`
to the previous completed end index to continue a bounded search.
Different word tuples can produce the same identifier; reported combination
counts are **not** unique-name counts. This is a dictionary/pattern search,
not an exhaustive search of all possible identifiers.

The tool stages CPU-verified candidates in a temporary file and publishes the
plain-text result only after a successful search. Failed searches can be retried. Existing files are never overwritten. Standard output
also reports `hash<TAB>name`; progress and timings go to standard error.
If a GPU batch finds more than 4,096 hits, the command fails explicitly;
rerun that range with a smaller batch. It never silently drops excess hits.

## Verify names through the decompiler

```text
hvk-tool decompile --target t8-ps4 file.lua --chunk-path ui/utility/example.lua --hash-names artifacts/found-names.txt -o recovered.lua
```

`--hash-names` accepts one ASCII identifier per nonempty line, not a TSV.
The decompiler computes each name's XHash itself. Its existing bounded case
solver checks the separate function-name hash, and successful output still
requires **complete byte-for-byte native recompilation**. Candidates cannot
override either hash or disable the final check. The library equivalent is
`decompiler::decompile_with_hash_names`. This option does not add debug hash
annotations or change the source language.

## Constructed aliases when readable names cannot be recovered

```text
target/release/t8-hash-search alias --hash 0x3e213b828e44ebe4 --sum-mod32 31 --device NVIDIA --left-bits 27 --right-bits 35 --limit 34359738368 --seconds 120 --output artifacts/alias-name.txt
```

This GPU-only command constructs an ASCII identifier with the required XHash;
**it does not claim to recover the original identifier text**. Feed its output
to `decompile --hash-names` exactly like a recovered dictionary name. No source
annotations, embedded bytecode, metadata overrides or compiler exceptions are
used. The identifier is an ordinary native `@identifier` preimage.

The wrapping djb2 function-name hash reduces modulo 32 to `5381 + sum(bytes)`.
For an untruncated dotted function path, derive `--sum-mod32` as:

```text
(stored_function_hash - 5381 - sum(ASCII("@" + logical_path + root + ".@"))) mod 32
```

Include every ordinary parent path component in `root`. For a method use `:@`
instead of `.@`. For a local table, use a root-name alias already verified
against its ordinary function-name hashes. This formula assumes the full
function path fits the compiler's 511-byte name limit. The remaining debug-hash
bits are checked by the decompiler's bounded case-alias solver, followed by
complete byte comparison; matching this low-bit constraint alone is insufficient.

The search appends a deterministic calibration salt and a sequence of `a`/`q`
choices to `--prefix` (default `hvk_alias_`). These letters differ only in bit
four. All candidates share the low four FNV bits; calibration makes their byte
sum follow the fifth FNV bit. A GPU meet-in-the-middle table searches the
remaining 59 bits. CPU code independently verifies every returned XHash and
byte sum before writing a candidate.

`--left-bits` defaults to 27: the table holds 2^27 prefixes in 2^28 slots and
uses **3 GiB of VRAM**. The table is bounded to 75% of device global memory and
the driver's maximum allocation size. Reduce the bit count on smaller GPUs.
`--right-bits` defaults to 35. `--start` and `--limit` bound suffix indices;
`--seconds` bounds query time after table construction. A bounded run can finish
without a match and prints its next suffix index for continuation. The same
prefix, bit counts and target reproduce the same table and search range;
resuming rebuilds the table. The backend requires OpenCL 64-bit atomics.

Alias names are usually long and artificial. They preserve compiled identity,
not human-readable original spelling. Names are emitted only after CPU hash
verification, and the normal decompiler emits source only after full parity.

## Validation and measured coverage

Asset filenames can be searched with `search --paths`. This accepts relative
ASCII paths containing letters, digits, underscores, hyphens, dots and slashes;
backslashes in complete candidates and patterns are normalized to slashes.
Absolute paths, empty components and dot/traversal components are rejected.
The default identifier search remains unchanged. Path hits are filename
candidates, not function identifier dictionary entries.

For example, combine directory and basename words on the GPU with
`search --paths --targets hashes.txt --words path-parts.txt --parts 2
--separator / --suffix .lua --backend gpu --output matches.txt`.
Every GPU hit is independently hashed on the CPU. Validate a recovered filename
against the chunk's main debug hash before renaming corpus files.

```text
cargo test -p hvk-dev-tools --bin t8-hash-search
cargo test -p hvk-dev-tools --bin t8-hash-search --features gpu -- --include-ignored
cargo test --test t8_ps4 constructed_identifier_alias_preserves_the_entire_chunk
```

GPU hardware tests are ignored by default. Explicit tests compare CPU/GPU
word-search hits across 1–8 word counts, patterns, nonzero starts, batch
boundaries and indices above 32 bits. Alias tests verify prefix calibration,
known preimages and suffix indices above 32 bits using small GPU tables.
These passed on the RTX 4070 Ti SUPER. A public, synthetic identifier collision
also passes complete native decompile/recompile byte parity without a GPU.

Private inventory found 2,252 distinct XHash constants across the eight initially
blocked files. Word searches recovered readable preimages; structured alias
search found six remaining XHash preimages while satisfying their function-name
low-bit constraints. All eight files now pass complete native byte parity.
A fresh full-corpus scan reports **4,087/4,087 unique chunks exact**, using the
local external preimage/alias dictionary. Original game bytes and the private
dictionary are not bundled in releases. The earlier self-contained baseline
without external names was 4,079/4,087; these are separate coverage claims.

Windows workspace tests, 309 canonical T6 stress cases, 6,892 T6 private corpus
files, GPU tests and strict Clippy pass. Linux x64 musl passes CPU tool and shared
recovery/stress tests. GPU execution was verified on Windows. For Linux GPU
execution use a native dynamically linked build and an installed OpenCL driver;
static musl executables cannot dynamically load GPU drivers.
