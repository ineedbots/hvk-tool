"""Checks for binary-log parsing and coverage accounting (no DLL required)."""
import importlib.util
import json
from pathlib import Path
import struct
import tempfile
import unittest
import random

SPEC = importlib.util.spec_from_file_location("coverage_tool", Path(__file__).with_name("havok-coverage.py"))
cov = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(cov)
GENERATOR_SPEC = importlib.util.spec_from_file_location("generator", Path(__file__).with_name("generate-havok-stress.py"))
generator = importlib.util.module_from_spec(GENERATOR_SPEC)
GENERATOR_SPEC.loader.exec_module(generator)


class CoverageTests(unittest.TestCase):
    def test_empty_log_is_a_collection_failure(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            log = root / "empty.log"
            log.write_bytes(b"")
            with self.assertRaisesRegex(ValueError, "missing binary BB table"):
                cov.read_drcov(log, root / "target.dll")

    def test_generated_unary_minus_cannot_start_a_comment(self):
        # Random programs have no intended comments or string literals. A unary
        # minus followed by the -1 leaf previously commented out the program.
        for index in range(1000):
            source = generator.generated_case(random.Random(0x54365043 + index), index)
            self.assertNotIn("--", source)

    def test_module_identity_binary_payload_and_duplicate_blocks(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            dll = root / "target.dll"
            header = ("DRCOV VERSION: 3\nDRCOV FLAVOR: drcov\n"
                      "Module Table: version 5, count 2\n"
                      "Columns: id, containing_id, start, end, entry, offset, preferred_base, checksum, timestamp, path\n"
                      f"0,0,0x180000000,0x180100000,0,0,0,0,0,{dll}\n"
                      f"1,1,0x200000000,0x200100000,0,0,0,0,0,{root / 'another.dll'}\n"
                      "BB Table: 4 bbs\n").encode()
            log = root / "test.log"
            log.write_bytes(header + b"".join(struct.pack("<IHH", *block) for block in
                                            [(0x100, 12, 0), (0x100, 12, 0), (0x200, 30, 1), (0x120, 5, 0)]))
            self.assertEqual(cov.read_drcov(log, dll), {(0x100, 12), (0x120, 5)})
            log.write_bytes(log.read_bytes()[:-1])
            with self.assertRaisesRegex(ValueError, "payload"):
                cov.read_drcov(log, dll)

    def test_missing_module_and_unsupported_layout_fail(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            log = root / "test.log"
            log.write_bytes(b"DRCOV VERSION: 3\nModule Table: version 5, count 0\nBB Table: 0 bbs\n")
            with self.assertRaisesRegex(ValueError, "missing"):
                cov.read_drcov(log, root / "target.dll")
            log.write_bytes(b"DRCOV VERSION: 2\nBB Table: 0 bbs\n")
            with self.assertRaisesRegex(ValueError, "version 3"):
                cov.read_drcov(log, root / "target.dll")

    def test_interval_union_does_not_cover_gaps_or_endpoints(self):
        blocks = [(10, 5), (12, 8), (20, 2), (30, 3)]
        self.assertEqual(cov.merge_intervals(blocks), [(10, 22), (30, 33)])
        self.assertEqual(cov.covered_addresses([9, 10, 21, 22, 29, 30, 32, 33], blocks), {10, 21, 30, 32})

    def test_static_block_entries_instruction_coverage_and_patch_exclusion(self):
        original = dict(start=0x100, name="?parse@Parser@hks@@", blocks=[
            dict(start=0x100, end=0x108, successors=[0x110], instructions=[[0x100, 3], [0x103, 5]]),
            dict(start=0x110, end=0x115, successors=[], instructions=[[0x110, 5]])])
        patched = dict(start=0x2FB50, name="?dumpHeader@BytecodeWriter@hks@@", blocks=[
            dict(start=0x2FB50, end=0x2FB60, successors=[], instructions=[[0x2FB50, 4], [0x2FB54, 4]])])
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            summary = cov.coverage_report({"functions": [original, patched]}, {(0x103, 5), (0x2FB50, 12)}, "t6-experimental", root)
            parser = summary["groups"]["parser-preprocessor"]
            self.assertEqual(parser["hit_blocks"], 0)
            self.assertEqual(parser["hit_instructions"], 1)
            self.assertEqual(summary["groups"]["replaced-excluded"]["functions"], 1)
            uncovered = json.loads((root / "uncovered-compiler-blocks.json").read_text())
            self.assertEqual(len(uncovered), 2)


if __name__ == "__main__":
    unittest.main()
