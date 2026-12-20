"""Differential T6/T7/T8 PC verification using the local game compiler oracles.

Each case runs in its own process. No Lua is executed. Proprietary images and
all raw results stay in the user-selected report directory.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import subprocess
import shutil
import sys
import time


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def focused_cases(target):
    if target == "t6-pc":
        yield from t6_cases()
        return
    for op in ("<<", ">>", "&", "|"):
        label = {"<<": "shl", ">>": "shr", "&": "and", "|": "or"}[op]
        yield label, f"local a,b=...; return a {op} b, 3 {op} a, a {op} 3, 3 {op} 5", False
    yield "precedence", "local a,b,c=...; return a|b&c,a&b|c,a+b<<c,a<<b+c,a<<b>>c,a<b&c", False
    yield "bitwise-boundaries", "return -1>>1, -1<<1, 1<<32, 1<<33, 1<<(-1), 1.5&3, 4294967295|0", False
    yield "require", 'local x=require "a.b"; return x,require("a.b")', False
    yield "require-field-local", 'local t=...; local require=f; return t.require "a.b",require "a.b"', False
    yield "function-names", 'local t={}; function t.A:b(x) return function(y) return self,x,y end end; return t', False
    if target == "t8-pc":
        yield "integer-literals", "return 0x123hi, 0xfffffff0hi", True
        yield "integer-ui64-extension", "return 0x1230hl", True
    else:
        yield "integer-literals", "return 0x123hi, 0x1230hl, 0xfffffff0hl", True
    for name, source in (
        ("modulo-positive", "return 1 % 1e-30"),
        ("modulo-negative", "return -1 % 1e-30"),
        ("modulo-signed-zero", "return -(1 % 1e-30)"),
        ("modulo-operand", "return (1 % 1e-30) / f()"),
    ):
        yield name, source, False
    yield "reject-local", "local =", False
    yield "reject-shift", "return 1 <<", False
    yield "reject-integer-disabled", "return 0x123hi", False
    if target == "t8-pc":
        yield from t8_cases()


def t8_cases():
    for name, source in (
        ("xhash-quoted", 'return @"Engine", @"CallingCards_CODE_CC", @"", @"a\\000b"'),
        ("xhash-key", 'local t={}; t.@Engine=1; return t.@Engine'),
        ("xhash-raw", 'return 0x3083c9b5de1d9371xh,0xffffffffffffffffxh'),
        ("xhash-name-value", 'return @Engine'),
        ("xhash-fields", 'local t={[@"a.b"]=@"A.B"}; return t[@"a.b"]'),
        ("require-long-string", 'return require [[a.b]]'),
        ("require-field", 'local t=...; return t.require "a.b"'),
        ("require-local", 'local require=f; return require "a.b"'),
        ("require-method", 'local t=...; return t:require "a.b"'),
        ("hash-function", 'local t={}; function t.MyUniqueMethod(x) return x end; return t'),
        ("require-255", 'return require "' + 'a'*255 + '"'),
        ("reject-xhash", 'return @123'),
    ):
        yield name, source, False


def t6_cases():
    for name, source, integers in (
        ("smoke", "local x = 2; return x + 3", False),
        ("require", 'local x=require "a.b"; return x,require("a.b")', False),
        ("require-field-local", 'local t=...; local require=f; return t.require "a.b",require "a.b"', False),
        ("function-names", 'local t={}; function t.A:b(x) return function(y) return self,x,y end end; return t', False),
        ("integer-literals", "return 0x123hi, 0xfffffff0hi", True),
        ("integer-ui64-extension", "return 0x1230hl", True),
        ("modulo-positive", "return 1 % 1e-30", False),
        ("modulo-negative", "return -1 % 1e-30", False),
        ("modulo-signed-zero", "return -(1 % 1e-30)", False),
        ("modulo-operand", "return (1 % 1e-30) / f()", False),
        ("reject-local", "local =", False),
        ("reject-shift", "return a << b", False),
        ("reject-integer-disabled", "return 0x123hi", False),
    ):
        yield name, source, integers


def classify_rejection(canonical, native, extension=None):
    rejected = canonical["code"] == 1 and "canonical compiler status " in canonical["stderr"]
    if extension:
        return "native-extension" if rejected and extension in canonical["stderr"] and native["code"] == 0 else "canonical-failed"
    # Positioned parser diagnostics distinguish syntax rejection from file/CLI errors.
    import re
    native_rejected = native["code"] == 1 and re.search(r"byte 0x[0-9a-f]+: ", native["stderr"])
    return "both-rejected" if rejected and native_rejected else "canonical-failed"


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--target", choices=("t6-pc", "t7-pc", "t8-pc"), default="t7-pc")
    p.add_argument("--game-dir", type=Path, help="Required for T6 imported game libraries")
    p.add_argument("--image", required=True, type=Path)
    p.add_argument("--oracle", type=Path, default=None)
    p.add_argument("--native", type=Path, default=Path("target/release/hvk-tool.exe"))
    p.add_argument("--stress", type=Path, help="Directory from generate-havok-stress.py")
    p.add_argument("--hash-map", type=Path, help="Optional T8 display names, recorded in report")
    p.add_argument("--boundary-probes", action="store_true", help="Include known T8 require-256 oracle abort; failures remain failures")
    p.add_argument("--output", required=True, type=Path, help="New report directory")
    p.add_argument("--jobs", type=int, default=4)
    args = p.parse_args()
    runner_digest = sha(__file__)
    if args.oracle is None:
        args.oracle = Path("target/i686-pc-windows-msvc/release/t6-game-compiler.exe" if args.target == "t6-pc" else f"target/release/{args.target[:2]}-game-compiler.exe")
    if args.target == "t6-pc" and args.game_dir is None:
        p.error("--target t6-pc requires --game-dir")
    if args.hash_map and args.target != "t8-pc":
        p.error("--hash-map requires --target t8-pc")
    if args.game_dir and args.target != "t6-pc":
        p.error("--game-dir requires --target t6-pc")
    oracle_flags = ["--game-dir", args.game_dir.resolve(strict=True)] if args.game_dir else []
    if args.hash_map:
        args.hash_map = args.hash_map.resolve(strict=True)
    if args.jobs < 1 or args.jobs > 16:
        p.error("--jobs must be between 1 and 16")
    for attr in ("image", "oracle", "native"):
        setattr(args, attr, getattr(args, attr).resolve(strict=True))
    args.output.mkdir(parents=True, exist_ok=False)
    original_tools = {kind: str(getattr(args, kind)) for kind in ("oracle", "native")}
    tools_dir = args.output / "tools"
    tools_dir.mkdir()
    # Concurrent Cargo checks can replace target/release executables. Execute
    # frozen copies so every case uses exactly the bytes recorded in the report.
    for kind in ("oracle", "native"):
        original = getattr(args, kind)
        digest = sha(original)
        frozen = (tools_dir / (kind + original.suffix)).resolve()
        shutil.copyfile(original, frozen)
        if sha(frozen) != digest:
            raise ValueError(f"tool changed during snapshot: {original}")
        setattr(args, kind, frozen)
    if args.hash_map:
        frozen_map = (tools_dir / "hash-map.csv").resolve()
        shutil.copyfile(args.hash_map, frozen_map)
        args.hash_map = frozen_map
    mapping_flags = ["--hash-map", args.hash_map] if args.hash_map else []
    mapping_digest = sha(args.hash_map) if args.hash_map else None
    cases = []
    for name, source, integers in focused_cases(args.target):
        path = args.output / (name + ".lua")
        path.write_text(source, encoding="utf-8")
        extensions = {"integer-ui64-extension": "60-bit literal not supported without HKS_UI64API"}
        if args.target == "t8-pc":
            extensions.update({"xhash-raw": "malformed number", "xhash-name-value": "<xhash_name>"})
        cases.append(dict(file=str(path.resolve()), name=name, logical="ui/oracle.lua", integers=integers,
                          expected_native_extension=extensions.get(name)))
    if args.boundary_probes and args.target == "t8-pc":
        path = args.output / "require-256.lua"
        path.write_text('return require "' + 'a'*256 + '"', encoding="utf-8")
        cases.append(dict(file=str(path.resolve()), name="require-256", logical="ui/oracle.lua", integers=False))
    if args.stress:
        manifest = json.loads((args.stress / "manifest.json").read_text())
        for case in manifest["cases"]:
            path = (args.stress / case["file"]).resolve(strict=True)
            if sha(path) != case["sha256"]:
                raise ValueError(f"source hash mismatch: {path}")
            cases.append(dict(file=str(path), name=path.stem, logical=case["logical"], integers=False))

    def invoke(command):
        try:
            r = subprocess.run([str(x) for x in command], capture_output=True, timeout=30)
            return dict(code=r.returncode, stdout=r.stdout.decode("utf-8", "replace"), stderr=r.stderr.decode("utf-8", "replace"))
        except subprocess.TimeoutExpired:
            return dict(code=None, stdout="", stderr="process timed out after 30 seconds")
        except OSError as error:
            return dict(code=None, stdout="", stderr=f"cannot start process: {error}")

    def verify(case):
        d = args.output / case["name"]
        d.mkdir()
        out, native, recovered, rebuilt = [d / x for x in ("canonical.luac", "native.luac", "recovered.lua", "rebuilt.luac")]
        flags = ["--integer-literals"] if case["integers"] else []
        canonical = invoke([args.oracle, args.image, case["file"], out, case["logical"], *flags, *oracle_flags])
        local = invoke([args.native, "compile", case["file"], "--target", args.target, "--chunk-path", case["logical"], "-o", native, *flags])
        result = dict(**case, source_sha256=sha(case["file"]), canonical=canonical, native=local)
        if canonical["code"] != 0:
            # Negative HKS statuses are expected compiler rejections. Crashes and
            # loader errors must never masquerade as agreement on invalid syntax.
            result["compile"] = classify_rejection(canonical, local, case.get("expected_native_extension"))
            result["roundtrip"] = "not-applicable"
            result["oracle_roundtrip"] = "not-applicable"
        else:
            result["canonical_sha256"] = sha(out)
            result["compile"] = "exact" if local["code"] == 0 and out.read_bytes() == native.read_bytes() else "different"
            decompile = invoke([args.native, "decompile", out, "--target", args.target, "--chunk-path", case["logical"], "-o", recovered, *mapping_flags])
            result["decompile"] = decompile
            result["roundtrip"] = "decompiler-failed"
            result["oracle_roundtrip"] = "decompiler-failed"
            if decompile["code"] == 0:
                recompile = invoke([args.native, "compile", recovered, "--target", args.target, "--chunk-path", case["logical"], "-o", rebuilt, *flags])
                result["recompile"] = recompile
                result["roundtrip"] = "exact" if recompile["code"] == 0 and out.read_bytes() == rebuilt.read_bytes() else "different"
                oracle_rebuilt = d / "canonical-rebuilt.luac"
                oracle_recompile = invoke([args.oracle, args.image, recovered, oracle_rebuilt, case["logical"], *flags, *oracle_flags])
                result["oracle_recompile"] = oracle_recompile
                result["oracle_roundtrip"] = "exact" if oracle_recompile["code"] == 0 and out.read_bytes() == oracle_rebuilt.read_bytes() else "different"
        (d / "result.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        return result

    before = sha(args.image)
    start = time.monotonic()
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        results = []
        for result in pool.map(verify, cases):
            results.append(result)
            if len(results) % 25 == 0 or result["compile"] not in ("exact", "both-rejected", "native-extension") or result["roundtrip"] not in ("exact", "not-applicable") or result["oracle_roundtrip"] not in ("exact", "not-applicable"):
                print(len(results), result["name"], result["compile"], result["roundtrip"], result["oracle_roundtrip"], flush=True)
    counts = {kind: {value: sum(r[kind] == value for r in results) for value in sorted({r[kind] for r in results})} for kind in ("compile", "roundtrip", "oracle_roundtrip")}
    report = dict(generation=args.target[:2], target=args.target, oracle={"t6-pc": "multiplayer", "t7-pc": "dedicated-server", "t8-pc": "shipping-game"}[args.target], image=str(args.image), game_dir=str(args.game_dir) if args.game_dir else None, image_sha256=before,
                  image_sha256_after=sha(args.image), oracle_sha256=sha(args.oracle), native_sha256=sha(args.native),
                  hash_map_sha256=mapping_digest,
                  original_tools=original_tools,
                  runner_sha256=runner_digest, seconds=time.monotonic()-start, counts=counts, cases=results)
    (args.output / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(counts, indent=2), flush=True)
    if before != report["image_sha256_after"]:
        raise ValueError("game image changed on disk")
    return int(any(r["compile"] not in ("exact", "both-rejected", "native-extension") or r["roundtrip"] not in ("exact", "not-applicable") or r["oracle_roundtrip"] not in ("exact", "not-applicable") for r in results))


if __name__ == "__main__":
    sys.exit(main())
