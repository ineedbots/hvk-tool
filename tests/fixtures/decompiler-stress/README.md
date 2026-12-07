# Generated compiler/decompiler regressions

Generate the sources from the repository root:

```powershell
python tools/generate-havok-stress.py --output artifacts/havok-stress-final --seed 1412845635 --count 256
$env:HVK_DECOMPILER_STRESS_ROOT = "$PWD/artifacts/havok-stress-final"
$env:HVK_REQUIRE_DECOMPILER_STRESS = '1'
cargo test --release --locked --test decompiler_stress
```

The output directory must be new. The corpus contains 53 fixed and 256 random
sources. The tracked manifest pins each source SHA-256 and the independently
verified T6 bytecode SHA-256, using logical chunk path `test.lua`.

All bytecode hashes agreed across the native Rust compiler, the pinned T6 C
compiler and the experimental patched HavokScript DLL. The untouched DLL uses a
different output format and is not a T6 byte-equality reference. No proprietary
source or bytecode is stored here. The generator emits these original test inputs
locally; the test checks source identity, compiler bytes, recovery and complete
native recompilation. Missing inputs fail when the environment variable is set;
`HVK_REQUIRE_DECOMPILER_STRESS=1` also forbids silently skipping the suite.

Generator SHA-256 for this manifest:
`75f6d313922a1d9e7fe03a1cfd956173a533a981ae3f410bec14fa68927f9f91`.
