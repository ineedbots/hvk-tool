# C compiler recovery targets

`manifest.tsv` pins the 144 local C golden chunks by filename and SHA-256.
They use logical chunk path `test.lua`. No bytecode or upstream source is
distributed in this directory. Use the existing C golden-generation workflow
and set `HVK_GOLDEN_DIR` to the resulting directory.

```powershell
$env:HVK_GOLDEN_DIR = "$PWD/artifacts/golden"
$env:HVK_REQUIRE_DECOMPILER_GOLDENS = '1'
cargo test --release --locked --test decompiler_goldens
```

The test checks each target's identity, decompiles it, and compares complete
native recompilation bytes. The requirement flag prevents silently skipping
the suite when its fixture directory is absent.
