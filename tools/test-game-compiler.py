"""Regression tests for differential-runner failure classification."""
import importlib.util
from pathlib import Path
import unittest
import subprocess
import sys

spec = importlib.util.spec_from_file_location("runner", Path(__file__).with_name("verify-game-compiler.py"))
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)

class Rejections(unittest.TestCase):
    def test_invalid_generation_flags(self):
        script = Path(__file__).with_name("verify-game-compiler.py")
        for flags in (("--target", "t7-pc", "--hash-map", "missing.csv"), ("--target", "t8-pc", "--game-dir", "missing")):
            result = subprocess.run([sys.executable, str(script), "--image", "missing.exe", "--output", "unused", *flags], capture_output=True, text=True)
            self.assertEqual(result.returncode, 2)
            self.assertIn("requires --target", result.stderr)

    def test_classification(self):
        canonical = dict(code=1, stderr="canonical compiler status -4: malformed number")
        syntax = dict(code=1, stderr="hvk-tool: source compilation failed: byte 0x6: expected name")
        operational = dict(code=1, stderr="file not found")
        self.assertEqual(runner.classify_rejection(canonical, syntax), "both-rejected")
        self.assertEqual(runner.classify_rejection(canonical, operational), "canonical-failed")
        unpositioned = dict(code=1, stderr="hvk-tool: source compilation failed: integer literal extensions require explicit enablement")
        self.assertEqual(runner.classify_rejection(canonical, unpositioned), "both-rejected")
        old_diagnostic = dict(code=1, stderr="hvk-tool: byte 0x6: expected name")
        self.assertEqual(runner.classify_rejection(canonical, old_diagnostic), "canonical-failed")
        self.assertEqual(runner.classify_rejection(canonical, syntax, "malformed number"), "canonical-failed")
        self.assertEqual(runner.classify_rejection(canonical, dict(code=0), "malformed number"), "native-extension")
        self.assertEqual(runner.classify_rejection(dict(code=1, stderr="malformed number"), dict(code=0), "malformed number"), "canonical-failed")
        self.assertEqual(runner.classify_rejection(dict(code=3221226505, stderr=canonical["stderr"]), syntax), "canonical-failed")

if __name__ == "__main__":
    unittest.main()
