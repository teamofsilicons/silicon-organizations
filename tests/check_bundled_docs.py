#!/usr/bin/env python3
"""Ensure registry/CLI documentation copies match the repository's canonical docs."""
from pathlib import Path

root = Path(__file__).resolve().parents[1]
for topic in ("index", "guide", "model", "api"):
    source = root / "docs" / f"{topic}.md"
    bundled = root / "crates/client/docs" / f"{topic}.md"
    assert source.read_bytes() == bundled.read_bytes(), (
        f"Bundled {topic} is stale. Copy {source} to {bundled} before packaging."
    )
print("All four bundled documentation topics match their canonical sources.")
