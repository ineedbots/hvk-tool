"""Recompile recovered sources from a completed DLL verification with C hksc."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import csv
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import subprocess
import sys


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report", type=Path, required=True, help="completed havok-coverage.py output directory")
    parser.add_argument("--compiler", type=Path, required=True, help="C hksc executable")
    parser.add_argument("--output", type=Path, required=True, help="new directory for C outputs and evidence")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--expected-count", type=int)
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("jobs must be positive")
    args.compiler = args.compiler.resolve(strict=True)
    args.report = args.report.resolve(strict=True)
    with (args.report / "cases.tsv").open(encoding="utf-8", newline="") as stream:
        rows = [r for r in csv.DictReader(stream, delimiter="\t") if r["profile"] == "t6-experimental"]
    if not rows or (args.expected_count is not None and len(rows) != args.expected_count):
        parser.error(f"unexpected case count: {len(rows)}")
    if any(r["compile_status"] != "ok" or r["comparison"] != "exact" or r["roundtrip"] != "exact" or r["detail"] for r in rows):
        parser.error("input report contains failed cases")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)

    def check(row):
        name = f"{int(row['index']):04d}"
        original = args.report / name
        if digest(original / "t6-experimental/output.luac") != row["actual"]:
            raise ValueError(f"bytecode identity changed: {name}")
        source = original / "t6-experimental/decompiled.lua"
        logical = json.loads((original / "input.json").read_text(encoding="utf-8"))["logical"]
        folder = args.output / name
        folder.mkdir()
        (folder / "input.lua").write_bytes(source.read_bytes())
        command = [str(args.compiler), "-a", "-c", "-m32", "--file-prefix-map=input.lua=" + logical,
                   "-o", "output.luac", "input.lua"]
        try:
            result = subprocess.run(command, cwd=folder, capture_output=True, timeout=30)
            (folder / "compile.log").write_bytes(result.stdout + result.stderr)
            actual = digest(folder / "output.luac") if result.returncode == 0 and (folder / "output.luac").is_file() else ""
            status = "exact" if actual == row["actual"] else "different" if actual else "compiler-error"
        except subprocess.TimeoutExpired:
            actual, status = "", "timeout"
        return dict(kind=row["kind"], file=row["file"], source_sha256=digest(source),
                    expected=row["actual"], actual=actual, status=status)

    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        results = list(pool.map(check, rows))
    with (args.output / "report.tsv").open("w", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(results[0]), delimiter="\t")
        writer.writeheader()
        writer.writerows(results)
    provenance = dict(utc=datetime.now(timezone.utc).isoformat(), command=sys.argv,
                      compiler_sha256=digest(args.compiler), verifier_sha256=digest(__file__),
                      oracle_report_sha256=digest(args.report / "cases.tsv"),
                      oracle_provenance_sha256=digest(args.report / "provenance.json"))
    (args.output / "provenance.json").write_text(json.dumps(provenance, indent=2) + "\n", encoding="utf-8")
    print(Counter((r["kind"], r["status"]) for r in results))
    return int(any(r["status"] != "exact" for r in results))


if __name__ == "__main__":
    sys.exit(main())
