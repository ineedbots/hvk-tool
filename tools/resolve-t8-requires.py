"""Match exported T8 require hashes against known corpus filenames.

Input roots contain fastfile directories followed by logical Lua paths.
Only verified, unambiguous module paths are emitted; inputs are never changed.
"""
import argparse
import json
import re
from collections import defaultdict
from pathlib import Path


def xhash(text):
    value = 0xCBF29CE484222325
    for byte in text.lower().encode("ascii"):
        value = ((value ^ byte) * 0x100000001B3) & 0x7FFFFFFFFFFFFFFF
    return value if text else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("roots", nargs="+", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--candidates", action="append", default=[], type=Path,
                        help="Additional newline-separated logical paths")
    args = parser.parse_args()
    candidates = defaultdict(set)
    occurrences = defaultdict(list)

    def candidate(path):
        module = path.lower().replace("\\", "/").removesuffix(".lua")
        if module.isascii() and 0 < len(module) <= 255:
            module = module.replace(".", "/")
            candidates[xhash(module)].add(module)

    for file in args.candidates:
        for line in file.read_text(encoding="utf-8").splitlines():
            candidate(line)
    for root in args.roots:
        if not root.is_dir():
            parser.error(f"not a directory: {root}")
        for file in sorted(root.rglob("*.lua")):
            relative = file.relative_to(root).as_posix()
            if "/" not in relative:
                continue
            logical = relative.split("/", 1)[1].lower()
            # The require lexer replaces every dot with a slash. File extensions
            # are removed before computing the ordinary module-path candidate.
            candidate(logical)
            for match in re.finditer(rb'x64:([0-9a-f]{1,16})(?![0-9a-f])', file.read_bytes()):
                occurrences[int(match[1], 16)].append(str(file))
    matches = {key: next(iter(candidates[key])) for key in occurrences
               if len(candidates[key]) == 1}
    args.output.mkdir(parents=True, exist_ok=False)
    (args.output / "mappings.csv").write_text(
        "".join(f"{key:016x},{matches[key]}\n" for key in sorted(matches)), encoding="utf-8")
    (args.output / "unresolved.txt").write_text(
        "".join(f"{key:016x}\n" for key in sorted(occurrences.keys() - matches.keys())), encoding="utf-8")
    (args.output / "unresolved.tsv").write_text(
        "hash\tfile\n" + "".join(
            f"{key:016x}\t{file}\n"
            for key in sorted(occurrences.keys() - matches.keys())
            for file in sorted(set(occurrences[key]))), encoding="utf-8")
    report = dict(distinct_hashes=len(occurrences), resolved=len(matches),
                  unresolved=len(occurrences) - len(matches),
                  occurrences=sum(map(len, occurrences.values())),
                  resolved_occurrences=sum(len(occurrences[key]) for key in matches))
    (args.output / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report))


if __name__ == "__main__":
    main()
