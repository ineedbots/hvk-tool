# T7 PS4 support

Select `--target t7-ps4` for stripped T7 PS4 HavokScript chunks. This profile
uses format 14, little-endian x64 size/address fields, 32-bit instructions and
float32 numbers. It shares the verified layout, opcode rules and source grammar
of [T7 PC](t7-pc.md). The supplied files contain two function-hash profiles.

The header is `1b4c7561510e0104080404000000`, identical to T7 PC. Automatic
library decoding labels that shared header T7 PC. Explicit target selection
preserves PS4 identity; the header alone cannot distinguish these platforms.
The default `t7-ps4` profile samples every byte when hashing, as T7 PC does.
The explicit compatibility profile `t7-ps4-hash2` samples every second byte,
as T6 does, while retaining T7 opcodes and format 14. Use that target for
stride-two chunks in both compilation and decompilation. Its assembly directive
is `.hvk 1 t7-ps4-hash2`. Neither hash profile is distinguishable by the header.
Compare the original main-function hash with the logical source identity under
each rule to select the applicable profile. Corpus
verification pins the compatibility subset by original SHA-256. For example,
`@ui/ffotd.lua(main chunk)` hashes to `0x221866c4` under the standard rule and
`0x9908ce29` under the compatibility rule. The supplied `ui/ffotd.lua` uses
the compatibility rule. A wrong profile causes exact decompilation to fail.

T6 PS4 remains a separate format-13 target (`t6-ps4`).

```text
hvk-tool --target t7-ps4 compile script.lua --chunk-path ui/example.lua -o compiled.lua
hvk-tool --target t7-ps4 decompile compiled.lua --chunk-path ui/example.lua -o recovered.lua
hvk-tool --target t7-ps4 disassemble compiled.lua --editable -o script.hvka
hvk-tool --target t7-ps4 assemble script.hvka --check -o restored.lua
```

Assembly uses `.hvk 1 t7-ps4`. Supply the original logical source path, excluding
the enclosing fastfile folder, when compiling or decompiling. Paths must be ASCII
and have no leading `@`. Compiled inputs may have the `.lua` extension.

## Verification corpus

The supplied corpus contains 7,055 occurrences in 12 fastfiles, with 4,039
distinct byte sequences and 3,597 logical source paths. Multiple versions of
the same logical path are preserved in the manifest. Of these, 6,585 occurrences
(3,569 distinct chunks) use stride-one hashes and 470 distinct chunks use
stride-two hashes. Every occurrence matches one of these rules for its logical
path.

```powershell
$env:HVK_T7_PS4_ROOT = 'C:/path/to/t7-ps4-fastfiles'
$env:HVK_REQUIRE_T7_PS4 = '1'
cargo test --release --locked --test t7_ps4 -- --show-output
```

All supplied originals pass: 7,055 SHA-256 checks and 4,039 exact chunk
roundtrips across both hash profiles.

The manifest pins every original SHA-256. Verification requires exact codec,
raw/editable/checked assembly, analysis and decompile-to-compile roundtrips for
every distinct chunk. Private bytes remain outside Git. A missing optional root
marks the test ignored; the require flag makes it an error. Public tests cover explicit
profile selection, ambiguous-header handling, compilation and CLI roundtrips.

As with T7 PC, exact corpus recovery does not prove universal compiler parity.
Canonical compiler verification is tracked in issue #22. Non-stripped debugging,
structures, and additional T7 platforms are outside this profile's scope.
