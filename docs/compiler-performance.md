# Compiler indexing and parser depth

The constant pool keeps serialized values in first-use order. A randomized
fingerprint index selects candidates, then full compiler equality resolves
collisions. Fingerprints borrow string bytes during hashing, so the index
does not retain a second copy of string payloads. Each fingerprint stores its
first candidate inline; only unequal fingerprint collisions allocate an overflow
vector. It does add a hash table. Lookups are expected constant time plus the cost of
hashing a payload, rather than scanning the full pool on every insertion.

Numeric keys normalize positive and negative float32 zero for lookup, while
the value vector retains the bits of the first inserted zero. NaNs are still
rejected. Raw boolean bytes, optional string representations and integer
constant variants retain their existing distinctions. Existing entries remain
available at the constant-pool limit, while new entries fail.

The parser carries expression depth in private metadata as it builds each
node. Argument lists and table fields accumulate their maximum child depth
once; suffix and binary operations combine cached depths. Public AST types and
the existing syntax/expression depth limits are unchanged. Function bodies
keep their independent checks and do not contribute to their enclosing
function expression's tree depth. No completed tree is rescanned for depth.

## Local measurement

The measurements below predate inline candidate storage. They describe the
original indexing/depth change; this allocation follow-up has not been benchmarked.

Run `cargo run --release --locked --example compiler_bench` from a checkout.
The probe performs one warm-up and reports the median of five timed operations,
including allocation and destruction. It tests unique numeric constants,
string insertion plus reuse, and parsing wide expressions with 96 suffixes.
Parser cases exercise parsing alone, independently of code generation limits.
The final cases compile a table 100 times per timed operation, at sizes 4, 16,
64 and 256, to include end-to-end compiler costs.
There are no timing-based assertions in the test suite. Compare checkouts using
separate Cargo target directories so shared same-name build outputs cannot
invalidate a baseline.

On the Windows x64 development host with Rust 1.100.0 and the repository's
release settings, the before/after measurements for size 16,000 were:

| Probe | Before | After | Approximate speedup |
| --- | ---: | ---: | ---: |
| Unique numeric constants | 71,979 us | 3,315 us | 22x |
| String insertion and reuse | 554,355 us | 7,064 us | 78x |
| Wide table with suffixes | 10,027 us | 5,497 us | 1.8x |
| Wide call with suffixes | 7,491 us | 4,694 us | 1.6x |

An additional Docker Linux x64 run with static musl, Rust 1.100.0 and separate
Cargo target directories produced these results at the same size:

| Probe | Before | After | Approximate speedup |
| --- | ---: | ---: | ---: |
| Unique numeric constants | 140,274 us | 6,547 us | 21x |
| String insertion and reuse | 1,880,090 us | 33,625 us | 56x |
| Wide table with suffixes | 27,767 us | 7,106 us | 3.9x |
| Wide call with suffixes | 21,991 us | 7,859 us | 2.8x |

These are local microbenchmarks against commit `6849402`, not guarantees for
all programs or hosts. Thread startup and allocator effects are included where
applicable. Smaller pools may gain less or pay indexing overhead; real compiler
performance also depends on code generation and source shape.

Batches of 100 table compilations had mixed results on both hosts:

| Table entries | Windows before | Windows after | Linux before | Linux after |
| --- | ---: | ---: | ---: | ---: |
| 4 | 13,255 us | 10,465 us | 39,531 us | 29,577 us |
| 16 | 10,689 us | 11,139 us | 31,854 us | 20,813 us |
| 64 | 13,441 us | 12,771 us | 36,934 us | 49,197 us |
| 256 | 22,822 us | 25,565 us | 62,393 us | 60,790 us |

These batches do not show a consistent end-to-end speedup for small sources.
Indexing trades extra hashing/allocation for avoiding large-pool scans; thread
scheduling also affects the measurements. The large-pool improvements should
not be presented as equivalent speedups for ordinary game files.

## Compatibility checks

Public regressions cover all constant variants, signed-zero first-use bits,
NaN rejection, a full 131,071-entry pool and expression-depth boundaries across
keys, values, arguments, grouping, unary/binary operators and suffixes. The
same parser boundary cases pass against the pre-change parser. Reference
hashes, required stress inputs, private exact-bytecode corpora and sanitizer
fuzz campaigns provide additional independent checks; pinned expectations
must never be regenerated from native output alone.
