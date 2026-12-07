"""Union compatible coverage runs without invoking the DLL again."""
import argparse
from collections import Counter
import csv
import importlib.util
import json
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("coverage_tool", Path(__file__).with_name("havok-coverage.py"))
cov = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(cov)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--map", type=Path, required=True)
    parser.add_argument("--runs", type=Path, nargs="+", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    metadata = json.loads(args.map.read_text(encoding="utf-8"))
    map_hash = cov.digest(args.map)
    documents = []
    for run in args.runs:
        doc = json.loads((run / "provenance.json").read_text(encoding="utf-8"))
        if doc["hashes"]["map"] != map_hash or doc["dll_sha256_before"] != metadata["dll_sha256"] or doc["dll_sha256_after"] != metadata["dll_sha256"]:
            raise ValueError(f"DLL/map mismatch: {run}")
        documents.append(doc)
    first = documents[0]
    if any(doc["instrumentation_hashes"] != first["instrumentation_hashes"] or any(
            doc["hashes"][key] != first["hashes"][key] for key in ("harness", "native", "drrun")) for doc in documents):
        raise ValueError("runs use different instrumentation or executables")
    args.output.mkdir(parents=True, exist_ok=False)
    provenance = dict(map_sha256=map_hash, summarizer_sha256=cov.digest(__file__),
                      analysis_source_sha256=cov.digest(Path(__file__).with_name("havok-coverage.py")), runs=[])
    observed = {p: set() for p in ("native", "t6-experimental")}
    statuses = Counter()
    failures = []
    for run in args.runs:
        identity = dict(path=str(run.resolve()), provenance_sha256=cov.digest(run / "provenance.json"),
                        cases_sha256=cov.digest(run / "cases.tsv"), coverage_sha256={})
        for profile in observed:
            path = run / profile / "observed-dll-blocks.json"
            if path.is_file():
                observed[profile].update(tuple(block) for block in json.loads(path.read_text()))
                identity["coverage_sha256"][profile] = cov.digest(path)
        with (run / "cases.tsv").open(encoding="utf-8", newline="") as stream:
            for row in csv.DictReader(stream, delimiter="\t"):
                statuses[f"{row['kind']}/{row['profile']}/{row['compile_status']}/{row['comparison']}/{row.get('c_comparison', 'not-run')}/{row['roundtrip']}"] += 1
                if row["compile_status"] != "ok" or row["detail"] or row["comparison"] not in ("exact", "native-format-not-comparable") or row.get("c_comparison", "not-run") not in ("exact", "not-run") or (row["profile"] == "t6-experimental" and row["roundtrip"] != "exact"):
                    failures.append(dict(run=str(run), **row))
        provenance["runs"].append(identity)
    summary = dict(statuses=statuses, failure_rows=len(failures), profiles={})
    for profile, blocks in observed.items():
        folder = args.output / profile
        folder.mkdir()
        summary["profiles"][profile] = cov.coverage_report(metadata, blocks, profile, folder)
    cov.write_json(args.output / "summary.json", summary)
    cov.write_json(args.output / "failures.json", failures)
    cov.write_json(args.output / "provenance.json", provenance)
    print(args.output.resolve())


if __name__ == "__main__":
    main()
