"""Resolve disposable test paths without depending on a developer's account."""

import os
from pathlib import Path
import tempfile
import uuid


def test_artifact_path():
    configured = os.environ.get("SCREEN_TEST_ARTIFACTS")
    root = Path(configured) if configured else Path(tempfile.gettempdir()) / "screen-tools-tests"
    return (root / uuid.uuid4().hex).resolve()
