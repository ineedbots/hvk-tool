# T8 PC

Select `--target t8-pc` for BO4 PC x64 compiled Lua. This profile supports native
compilation, byte-verified decompilation, disassembly and assembly. It uses
format 14, little endian, eight-byte size/address fields, float32 numbers, the
T8 instruction family and TXHASH constants.

PC and PS4 share the observed serialized layout and hashing rules. The explicit
PC target retains its identity in the API and `.hvk 1 t8-pc` assembly directive.
Automatic binary decoding continues to default to T8 PS4 because these bytes
cannot identify the originating platform. Use explicit target selection for PC.
Older generation type tables are rejected when selecting this profile.

```text
hvk-tool --target t8-pc compile source.lua --chunk-path ui/example.lua -o compiled.lua
hvk-tool --target t8-pc decompile compiled.lua --chunk-path ui/example.lua -o recovered.lua
hvk-tool --target t8-pc disassemble compiled.lua --editable -o example.hvka
hvk-tool --target t8-pc assemble example.hvka --check -o restored.lua
```

Use the original logical filename without its fastfile prefix. Compiled inputs
usually have a `.lua` extension; the corpus also includes compiled `default.txt`.
The source hash literals, require-path handling and optional `--hash-names`
dictionary follow the [T8 syntax and hashing rules](t8-ps4.md). Every successful
decompilation must pass complete native byte-for-byte recompilation.

## Verification result

All **4,793/4,793 file occurrences** pass exact codec, raw/editable assembly,
analysis and decompile-to-compile verification with the external T8 dictionary.
All original SHA-256 identities and main-function hashes were checked. No
occurrences were skipped or excluded, including duplicate byte sequences.
The dictionary SHA-256 is
`5717a73c3d9a832a4dea3dc346c42601d490a7a2c8ebce715a8caf091b15b806`.
Without the dictionary, **4,785/4,793 occurrences** pass. The eight failures
have the same paths and diagnostics as the [PS4 cases](t8-ps4.md). They need
identifier candidates to reproduce named function hashes. To reproduce this
baseline, unset `HVK_T8_HASH_NAMES` and run the same strict test below. It
reports all eight failures and exits unsuccessfully.

## Reproducing corpus checks

The SHA-256 manifest in `tests/fixtures/t8-pc/manifest.tsv` pins 4,793 file
occurrences and 4,447 unique byte sequences across six fastfiles. It records
logical paths independently of the fastfile directory. No proprietary bytes or
generated identifier dictionaries are committed.

Set `HVK_T8_PC_ROOT` to the directory containing the fastfile folders and
`HVK_T8_HASH_NAMES` to a text file of candidate identifiers, one per line.

```powershell
$env:HVK_T8_PC_ROOT = 'C:/path/to/t8-pc-lua'
$env:HVK_REQUIRE_T8_PC = '1'
$env:HVK_T8_HASH_NAMES = 'artifacts/t8/recovered-exact/hash-names.txt'
cargo test --release --locked --test t8_pc shipping_roundtrips -- --show-output
```

This gate verifies every occurrence, including duplicates: SHA-256, main
function identity, exact codec, raw and checked editable assembly, analysis,
decompilation and explicit PC recompilation. Cargo ignores this test when the root is
unset and optional. Setting the require flag without the root fails.

The optional dictionary is external and may include hash-equivalent identifier
aliases rather than original spellings. It cannot override stored hashes or the
complete recompilation gate. See the [research tool](t8-hash-search.md) for
dictionary generation. The [game-linked T8 PC oracle](t8-game-oracle.md) now
verifies 332 accepted authored inputs and both recompilation paths exactly.
The corpus and finite oracle suite do not establish correctness for every
possible source or other builds.
