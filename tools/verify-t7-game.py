"""Compatibility entry point; defaults to the T7 PC oracle."""
import runpy
from pathlib import Path

if __name__ == "__main__":
    runpy.run_path(str(Path(__file__).with_name("verify-game-compiler.py")), run_name="__main__")
