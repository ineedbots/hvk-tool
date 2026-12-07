"""Independently compile native-recovered target sources with the C oracle."""
import argparse
import concurrent.futures
import hashlib
import json
from pathlib import Path
import subprocess


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target', choices=['t6-xbox360', 't6-ps4', 't6-ps3', 't6-wiiu', 't6-pc64', 't6-ps5'], default='t6-xbox360')
    parser.add_argument('--root', type=Path, required=True)
    parser.add_argument('--native', type=Path, required=True)
    parser.add_argument('--c-compiler', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--jobs', type=int, default=4)
    args = parser.parse_args()
    if not 1 <= args.jobs <= 32:
        parser.error('--jobs must be between 1 and 32')
    fixture, count, platform = {
        't6-ps4': ('ps4', 324, 'orbis'),
        't6-xbox360': ('xbox360', 1033, 'xenon'),
        't6-ps3': ('ps3', 1033, 'ps3'),
        't6-wiiu': ('wiiu', 1129, 'wiiu'),
        't6-pc64': ('pc64', 1169, 'windows'),
        't6-ps5': ('ps5', 1034, 'orbis'),
    }[args.target]
    manifest = Path(__file__).resolve().parents[1] / f'tests/fixtures/{fixture}/manifest.tsv'
    rows = [line.split('\t') for line in manifest.read_text().splitlines()[1:]]
    if len(rows) != count:
        raise ValueError(f'expected {count} pinned {args.target} inputs')
    native, compiler = args.native.resolve(strict=True), args.c_compiler.resolve(strict=True)
    root = args.root.resolve(strict=True)
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    identities = {'native': sha(native), 'c_compiler': sha(compiler), 'manifest': sha(manifest), 'verifier': sha(Path(__file__))}

    def verify(item):
        index, (relative, expected) = item
        case = output / f'{index:04}'
        case.mkdir()
        target = root / relative
        logical = relative.split('/', 1)[1]
        result = {'file': relative, 'expected_sha256': expected, 'status': 'failed'}
        try:
            if sha(target) != expected:
                raise ValueError('target identity mismatch')
            source = case / 'input.lua'
            commands = [
                [str(native), '--target', args.target, 'decompile', str(target), '--chunk-path', logical, '-o', str(source)],
                [str(compiler), '-a', '-c', '-m' + platform, *(['-m64'] if args.target == 't6-pc64' else []), '--file-prefix-map=input.lua=' + logical, '-o', 'output.lua', 'input.lua'],
            ]
            for number, command in enumerate(commands):
                process = subprocess.run(command, cwd=case, capture_output=True, timeout=120)
                (case / f'{number}.log').write_bytes(process.stdout + process.stderr)
                if process.returncode:
                    raise ValueError(f'command {number} exited {process.returncode}')
            result['source_sha256'] = sha(source)
            result['actual_sha256'] = sha(case / 'output.lua')
            if result['actual_sha256'] != expected:
                raise ValueError('C compiler output differs from target')
            result['status'] = 'exact'
        except (OSError, ValueError, subprocess.TimeoutExpired) as error:
            result['error'] = str(error)
        return result

    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        results = list(pool.map(verify, enumerate(rows)))
    if any(sha(path) != identities[key] for key, path in [('native', native), ('c_compiler', compiler), ('manifest', manifest), ('verifier', Path(__file__))]):
        raise RuntimeError('verification tool identity changed during run')
    report = {'identities': identities, 'target': args.target, 'commands': [f'hvk-tool --target {args.target} decompile', f'hksc -a -c -m{platform} ' + ('-m64 ' if args.target == 't6-pc64' else '') + '--file-prefix-map=input.lua=<logical> -o output.lua input.lua'], 'count': len(results), 'exact': sum(row['status'] == 'exact' for row in results), 'cases': results}
    (output / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    print(f"{report['exact']}/{report['count']} C compiler outputs match {args.target} bytes")
    return int(report['exact'] != report['count'])


if __name__ == '__main__':
    raise SystemExit(main())
