# T6 LUI game-bytecode comparison

> Paths under `artifacts/` describe local development outputs. They are ignored
> by Git and are not included in release archives; regenerate them using the
> documented tools and your own reference inputs.

On December 6, 2026, the native Rust compiler reproduced **369 of 369 available
source/target pairs byte for byte**, with zero compilation errors or mismatches.
This compares complete serialized bytecode, including instructions, constant
ordering, function hashes, padding and headers.

Source: <https://github.com/B2ORG/t6-lui>, pinned commit
`34ddae931623b3d14d8ef9afbbf83dd254eba3a0`.
Targets: local game dump at
`C:/path/to/zone_raw`.
The compiled targets have a `.lua` extension.

| Fastfile | Exact | Missing target |
| --- | ---: | ---: |
| patch | 0 | 321 |
| patch_mp | 0 | 326 |
| patch_ui_mp | 0 | 153 |
| patch_ui_zm | 48 | 0 |
| patch_zm | 296 | 0 |
| zm_buried_patch | 3 | 0 |
| zm_prison_patch | 9 | 0 |
| zm_tomb_patch | 13 | 0 |
| Total | 369 | 800 |

Pairs use the same relative fastfile directory and script path in both trees.
The compiler's logical chunk path excludes the fastfile directory, for example
`ui_mp/t6/zombie/selectstartloczombie.lua`. Sources and target bytes are unmodified.
No reference C compiler is invoked by this comparison.

The remaining 800 repository files are untested against their original targets.
Of these, 537 logical paths occur somewhere else in the dump, but cross-fastfile
files can have different versions; they are deliberately not counted as matching
original targets. These results establish parity for this available zombie-mode
corpus, not all multiplayer scripts or arbitrary Lua programs.

Reproduce from the repository root (source checkout and game assets stay local):

```powershell
git clone https://github.com/B2ORG/t6-lui.git .references/t6-lui
git -C .references/t6-lui checkout 34ddae931623b3d14d8ef9afbbf83dd254eba3a0
New-Item -ItemType Directory -Force artifacts | Out-Null
cargo run --release --locked --example corpus_compare -- `
  .references/t6-lui `
  C:/path/to/zone_raw `
  artifacts/t6-lui-corpus.tsv
```

The TSV records every repository source with its outcome and first structural
difference when applicable. Exact matches require full output byte equality.
Reports, fetched sources and game assets are ignored by Git. The example only
reads the source and dump trees and writes the requested report.
