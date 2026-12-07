"""Collect per-input drcov coverage and compare patched DLL output to references.

Development tool; Python standard library only. Never executes Lua bytecode.
"""
import argparse
from bisect import bisect_right
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import csv
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
import sys
import time

REPO = Path(__file__).resolve().parent.parent
COLLECTOR_SOURCE = Path(__file__).read_bytes()
PINNED_DLL = "08b4e0647d759b683f268aada071aef2ffd1cd889c5c8b04868036ba6ce3ab05"
# Whole-routine detours in havok-dll-patches.rs. The global-cache branch remains
# original DLL code with one changed branch, and is labelled separately below.
REPLACED = {0x2FB50, 0x30D10, 0x30780, 0x2F6E0, 0x30AB0, 0x5DDD0, 0x2C0A0, 0x5A850}
BRANCH_PATCH = 0x7561B


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_json(path, value):
    Path(path).write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def read_drcov(path, dll):
    """Parse pinned drcov v3/module-table-v5 binary logs; reject other layouts."""
    raw = Path(path).read_bytes()
    marker = re.search(rb"(?m)^BB Table: (\d+) bbs\r?\n", raw)
    if not marker:
        raise ValueError("missing binary BB table")
    header = raw[:marker.start()].decode("utf-8")
    if not header.startswith("DRCOV VERSION: 3\n") and not header.startswith("DRCOV VERSION: 3\r\n"):
        raise ValueError("expected drcov version 3")
    if "Module Table: version 5," not in header:
        raise ValueError("expected module table version 5")
    ids = set()
    for line in header.splitlines():
        columns = line.split(",", 9)
        if len(columns) != 10 or not columns[0].strip().isdigit():
            continue
        module_path = columns[9].strip()
        if Path(module_path).resolve() == dll.resolve():
            ids.add(int(columns[0]))
    if not ids:
        raise ValueError("target DLL missing from module table")
    count = int(marker[1])
    payload = raw[marker.end():]
    if len(payload) != count * 8:
        raise ValueError("truncated or unexpected BB payload")
    return {(rva, size) for rva, size, module in struct.iter_unpack("<IHH", payload)
            if module in ids and size > 0}


def merge_intervals(blocks):
    result = []
    for start, size in sorted(blocks):
        end = start + size
        if result and start <= result[-1][1]:
            result[-1] = (result[-1][0], max(end, result[-1][1]))
        else:
            result.append((start, end))
    return result


def covered_addresses(addresses, blocks):
    intervals = merge_intervals(blocks)
    starts = [start for start, _ in intervals]
    result = set()
    for address in addresses:
        index = bisect_right(starts, address) - 1
        if index >= 0 and address < intervals[index][1]:
            result.add(address)
    return result


def group_for(name):
    # Explicit symbol-based candidate scope, not a claim of static reachability.
    if "CompilerLexer@" in name or "CompilerReader@" in name:
        return "lexer"
    if "Parser@" in name or "Preprocessor@" in name:
        return "parser-preprocessor"
    if "CodeGenerator@" in name:
        return "optimizer" if any(s in name.lower() for s in ("fold", "optimi")) else "codegen"
    if "BytecodeWriter@" in name or "dumpPrototypes@StructProto@" in name:
        return "serializer"
    if any(s in name for s in ("Compiler@hks", "CompilerFunc", "SimpleCompilerState@")):
        return "compiler-entry-errors"
    return "other-dll"


def coverage_report(metadata, observed, profile, output):
    intervals = merge_intervals(observed)
    starts = [start for start, _ in intervals]

    def executed(address):
        index = bisect_right(starts, address) - 1
        return index >= 0 and address < intervals[index][1]

    groups = {}
    functions = []
    uncovered = []
    for function in metadata["functions"]:
        replaced = profile == "t6-experimental" and function["start"] in REPLACED
        group = "replaced-excluded" if replaced else group_for(function["name"])
        row = dict(group=group, rva=hex(function["start"]), name=function["name"],
                   blocks=0, hit_blocks=0, instructions=0, hit_instructions=0,
                   modified_branch=any(b["start"] <= BRANCH_PATCH < b["end"]
                                       for b in function["blocks"]) and profile == "t6-experimental")
        for block in function["blocks"]:
            row["blocks"] += 1
            hit = executed(block["start"])
            row["hit_blocks"] += int(hit)
            row["instructions"] += len(block["instructions"])
            row["hit_instructions"] += sum(executed(i[0]) for i in block["instructions"])
            if not hit and group not in ("other-dll", "replaced-excluded"):
                uncovered.append(dict(group=group, function=function["name"],
                                      function_rva=hex(function["start"]), rva=hex(block["start"]),
                                      end=hex(block["end"]), successors=[hex(s) for s in block["successors"]]))
        functions.append(row)
        totals = groups.setdefault(group, Counter())
        for key in ("blocks", "hit_blocks", "instructions", "hit_instructions"):
            totals[key] += row[key]
        totals["functions"] += 1
        totals["hit_functions"] += int(row["hit_instructions"] > 0)
    with (output / "functions.tsv").open("w", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(functions[0]), delimiter="\t")
        writer.writeheader()
        writer.writerows(functions)
    write_json(output / "uncovered-compiler-blocks.json", uncovered)
    write_json(output / "observed-dll-blocks.json", sorted(observed))
    return {"groups": groups, "observed_dll_block_ranges": len(observed),
            "observed_dll_bytes": sum(end-start for start, end in intervals),
            "uncovered_compiler_blocks": len(uncovered)}


def run_process(command, directory, label, timeout, cwd=None):
    # Popen's Windows process group + taskkill /T bounds the instrumentation tree,
    # not just drrun. Logs and partial coverage remain available for diagnosis.
    with (directory / (label + ".log")).open("wb") as log:
        process = subprocess.Popen([str(c) for c in command], stdout=log, stderr=subprocess.STDOUT, cwd=cwd,
                                   creationflags=subprocess.CREATE_NEW_PROCESS_GROUP if sys.platform == "win32" else 0)
        try:
            return process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            if sys.platform == "win32":
                subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                               stdout=log, stderr=log, check=False)
            else:
                process.kill()
            process.wait()
            return "timeout"


def cases_from(args):
    if args.golden_root:
        for source in sorted(args.golden_root.glob("*.lua")):
            expected = source.with_suffix(".luac")
            if not expected.is_file():
                raise ValueError(f"missing golden: {expected}")
            yield dict(kind="c-golden", file=source.name, source=str(source.resolve()),
                       logical="test.lua", expected=digest(expected))
    if args.dump_root:
        with (REPO / "tests/fixtures/decompiler-corpus/full-pc-manifest.tsv").open(encoding="utf-8-sig") as stream:
            for entry in csv.DictReader(stream, delimiter="\t"):
                yield dict(kind="full-pc", file=entry["file"],
                           bytecode=str((args.dump_root / entry["file"]).resolve()),
                           logical=entry["file"].split("/", 1)[1], expected=entry["sha256"].lower())
    if args.inputs:
        manifest = json.loads(args.inputs.read_text(encoding="utf-8"))
        for entry in manifest["cases"]:
            source = args.inputs.parent / entry["file"]
            if digest(source) != entry["sha256"]:
                raise ValueError(f"generated source hash mismatch: {source}")
            yield dict(kind="generated", file=entry["file"], source=str(source.resolve()),
                       logical=entry.get("logical", "test.lua"), expected="")


def execute_case(args, indexed_case):
    index, case = indexed_case
    rows = []
    coverage = {}
    directory = args.output / f"{index:04d}"
    directory.mkdir()
    case = dict(case)
    source = Path(case.get("source", directory / "recovered.lua"))
    preparation = None
    if "bytecode" in case:
        if digest(case["bytecode"]) != case["expected"]:
            preparation = "input-hash-mismatch"
        elif run_process([args.native, "decompile", case["bytecode"], "--chunk-path", case["logical"], "-o", source], directory, "decompile", args.timeout) != 0:
            preparation = "decompiler-error"
    case["source_sha256"] = digest(source) if source.is_file() else ""
    write_json(directory / "input.json", case)
    for profile in args.profiles:
        folder = directory / profile
        folder.mkdir()
        row = dict(index=index, kind=case["kind"], file=case["file"], profile=profile,
                   compile_status=preparation or "pending", comparison="not-run",
                   expected=case["expected"], actual="", dll_blocks=0, new_dll_blocks=0,
                   new_compiler_instructions=0, rust_sha256="", c_sha256="",
                   c_comparison="not-run", roundtrip="not-run", detail="")
        rows.append(row)
        if preparation:
            continue
        binary = folder / "output.luac"
        command = [args.drrun, "-msgbox_mask", "0", "-stderr_mask", "0xf",
                   "-t", "drcov", "-logdir", folder, "--",
                   args.harness, args.dll, source, binary, case["logical"], "--profile", profile]
        status = run_process(command, folder, "compile", args.timeout)
        row["compile_status"] = "ok" if status == 0 else str(status)
        try:
            blocks = set()
            logs = list(folder.glob("drcov.*.log"))
            if not logs:
                raise ValueError("no drcov logs")
            for log in logs:
                blocks.update(read_drcov(log, args.dll))
            row["dll_blocks"] = len(blocks)
            coverage[profile] = blocks
        except (ValueError, UnicodeError) as error:
            row["detail"] = "coverage-error: " + str(error)
        if status != 0 or not binary.is_file():
            continue
        row["actual"] = digest(binary)
        if profile == "native":
            row["comparison"] = "native-format-not-comparable"
            continue
        rust_output = folder / "rust.luac"
        result = run_process([args.native, "compile", source, "--chunk-path", case["logical"], "-o", rust_output], folder, "rust-compile", args.timeout)
        if result == 0 and rust_output.is_file():
            rust_hash = digest(rust_output)
            row["rust_sha256"] = rust_hash
            if not row["expected"]:
                row["expected"] = rust_hash
            row["comparison"] = "exact" if row["expected"] == row["actual"] == rust_hash else "different"
        else:
            row["comparison"] = "rust-compiler-error"
        if args.c_compiler:
            c_directory = folder / "c-reference"
            c_directory.mkdir()
            (c_directory / "input.lua").write_bytes(source.read_bytes())
            result = run_process([args.c_compiler, "-a", "-c", "-m32",
                                  "--file-prefix-map=input.lua=" + case["logical"],
                                  "-o", "reference.luac", "input.lua"],
                                 c_directory, "compile", args.timeout, cwd=c_directory)
            c_binary = c_directory / "reference.luac"
            row["c_sha256"] = digest(c_binary) if c_binary.is_file() else ""
            row["c_comparison"] = ("exact" if digest(c_binary) == row["actual"] else "different") if result == 0 and c_binary.is_file() else "compiler-error"
        recovered = folder / "decompiled.lua"
        result = run_process([args.native, "decompile", binary, "--chunk-path", case["logical"], "-o", recovered], folder, "roundtrip-decompile", args.timeout)
        if result != 0:
            row["roundtrip"] = "decompiler-error"
        else:
            # Decompile already gates on exact native recompilation. Also
            # recompile recovered source with the DLL outside coverage,
            # so coverage attribution stays specific to the input source.
            recovered_binary = folder / "recompiled.luac"
            result = run_process([args.harness, args.dll, recovered, recovered_binary, case["logical"], "--profile", profile], folder, "roundtrip-compile", args.timeout)
            row["roundtrip"] = ("exact" if digest(recovered_binary) == row["actual"] else "different") if result == 0 else "dll-compiler-error"
    return rows, coverage


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dll", type=Path, required=True)
    parser.add_argument("--drrun", type=Path, required=True)
    parser.add_argument("--map", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--harness", type=Path, default=REPO / "artifacts/windows/havok-dll-compiler.exe")
    parser.add_argument("--native", type=Path, default=REPO / "artifacts/windows/hvk-tool.exe")
    parser.add_argument("--c-compiler", type=Path, help="additional independent T6 C compiler reference")
    parser.add_argument("--golden-root", type=Path)
    parser.add_argument("--dump-root", type=Path)
    parser.add_argument("--inputs", type=Path, help="generator manifest.json")
    parser.add_argument("--baseline", type=Path, help="previous coverage output; report new compiler instructions relative to it")
    parser.add_argument("--profiles", nargs="+", choices=["native", "t6-experimental"], default=["native", "t6-experimental"])
    parser.add_argument("--limit", type=int, help="smoke test: first N inputs only")
    parser.add_argument("--timeout", type=float, default=30)
    parser.add_argument("--jobs", type=int, default=4, help="independent harness processes; results merged in input order")
    args = parser.parse_args()
    for key in ("dll", "drrun", "map", "harness", "native"):
        path = getattr(args, key).resolve(strict=True)
        setattr(args, key, path)
    if args.c_compiler:
        args.c_compiler = args.c_compiler.resolve(strict=True)
    if args.jobs <= 0 or args.timeout <= 0 or (args.limit is not None and args.limit <= 0):
        parser.error("jobs, timeout and limit must be positive")
    if len(set(args.profiles)) != len(args.profiles):
        parser.error("profiles must be unique")
    metadata = json.loads(args.map.read_text(encoding="utf-8"))
    before = digest(args.dll)
    if before != PINNED_DLL or metadata["dll_sha256"] != before:
        parser.error("DLL/map must match the pinned DLL hash")
    cases = list(cases_from(args))
    if args.limit:
        cases = cases[:args.limit]
    if not cases:
        parser.error("no inputs selected")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    (args.output / "collector-source.py").write_bytes(COLLECTOR_SOURCE)
    provenance = dict(utc=datetime.now(timezone.utc).isoformat(), python=sys.version,
                      command=sys.argv, dll_sha256_before=before,
                      hashes={key: digest(getattr(args, key)) for key in ("drrun", "map", "harness", "native")},
                      source_hashes={name: digest(REPO / "tools" / name) for name in
                                     ("havok-coverage.py", "havok-dll-compiler.rs", "havok-dll-patches.rs")},
                      scope="symbol-based compiler candidate functions; all process phases included; no edge coverage",
                      replaced_rvas=[hex(rva) for rva in sorted(REPLACED)])
    provenance["source_hashes"]["havok-coverage.py"] = hashlib.sha256(COLLECTOR_SOURCE).hexdigest()
    write_json(args.output / "provenance.json", provenance)
    if args.c_compiler:
        provenance["c_compiler_sha256"] = digest(args.c_compiler)
    observed = {p: set() for p in args.profiles}
    compiler_addresses = {p: {address for function in metadata["functions"]
                             if group_for(function["name"]) != "other-dll"
                             and not (p == "t6-experimental" and function["start"] in REPLACED)
                             for block in function["blocks"] for address, _ in block["instructions"]}
                          for p in args.profiles}
    baseline_hits = {p: set() for p in args.profiles}
    if args.baseline:
        baseline_provenance = args.baseline / "provenance.json"
        previous = json.loads(baseline_provenance.read_text(encoding="utf-8"))
        if previous["dll_sha256_before"] != before or previous["hashes"]["map"] != digest(args.map):
            raise ValueError("baseline DLL/map differs")
        provenance["baseline_provenance_sha256"] = digest(baseline_provenance)
        for profile in args.profiles:
            blocks = json.loads((args.baseline / profile / "observed-dll-blocks.json").read_text())
            baseline_hits[profile] = covered_addresses(compiler_addresses[profile], blocks)
    seen_compiler = {p: set(hits) for p, hits in baseline_hits.items()}
    tool_root = args.drrun.parent.parent
    config = tool_root / "tools/drcov.drrun64"
    client = [line.split("=", 1)[1] for line in config.read_text().splitlines()
              if line.startswith("CLIENT64_REL=")]
    if len(client) != 1:
        raise ValueError("expected one relative x64 drcov client path")
    provenance["instrumentation_hashes"] = {str(path.relative_to(tool_root)): digest(path) for path in
        (config, tool_root / client[0], tool_root / "lib64/release/dynamorio.dll",
         tool_root / "ext/lib64/release/drcovlib.dll")}
    if args.baseline:
        if previous.get("instrumentation_hashes") != provenance["instrumentation_hashes"] or any(
                previous["hashes"][key] != provenance["hashes"][key] for key in ("harness", "native", "drrun")):
            raise ValueError("baseline instrumentation/harness/native executable differs; collect a matching baseline")
    rows = []
    started = time.monotonic()
    try:
        with ThreadPoolExecutor(max_workers=args.jobs) as pool:
            results = pool.map(lambda item: execute_case(args, item), enumerate(cases))
            for index, (case_rows, case_coverage) in enumerate(results):
                for row in case_rows:
                    profile = row["profile"]
                    blocks = case_coverage.get(profile, set())
                    row["new_dll_blocks"] = len(blocks - observed[profile])
                    observed[profile].update(blocks)
                    hits = covered_addresses(compiler_addresses[profile], blocks)
                    row["new_compiler_instructions"] = len(hits - seen_compiler[profile])
                    seen_compiler[profile].update(hits)
                rows.extend(case_rows)
                if (index + 1) % 50 == 0:
                    print(f"{index+1}/{len(cases)} inputs, {time.monotonic()-started:.1f}s", flush=True)
    finally:
        with (args.output / "cases.tsv").open("w", encoding="utf-8", newline="") as stream:
            if rows:
                writer = csv.DictWriter(stream, fieldnames=list(rows[0]), delimiter="\t")
                writer.writeheader()
                writer.writerows(rows)
        summary = {}
        for profile, blocks in observed.items():
            folder = args.output / profile
            folder.mkdir()
            summary[profile] = coverage_report(metadata, blocks, profile, folder)
            summary[profile]["statuses"] = dict(Counter(
                f"{r['compile_status']}/{r['comparison']}/{r['roundtrip']}" for r in rows if r["profile"] == profile))
            summary[profile]["compiler_instructions_new_vs_baseline"] = len(seen_compiler[profile] - baseline_hits[profile])
            summary[profile]["c_reference_statuses"] = dict(Counter(
                r["c_comparison"] for r in rows if r["profile"] == profile))
        write_json(args.output / "summary.json", summary)
        provenance.update(dll_sha256_after=digest(args.dll), elapsed_seconds=time.monotonic()-started)
        write_json(args.output / "provenance.json", provenance)
        print(json.dumps(summary, indent=2), flush=True)
    if before != provenance["dll_sha256_after"]:
        raise RuntimeError("DLL changed on disk")
    if any(r["compile_status"] != "ok" or r["detail"] or
           r["comparison"] not in ("exact", "native-format-not-comparable") or
           r["c_comparison"] not in ("exact", "not-run") or
           (r["profile"] == "t6-experimental" and r["roundtrip"] != "exact") for r in rows):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
