from __future__ import annotations

from pathlib import Path

import pytest

from hiob_data.ownership import can_write, normalize_track
from hiob_data.ownership_ssot import (
    assert_consent_log_owner_hermes,
    load_ownership_manifest,
)


def test_normalization_and_unregistered_policy() -> None:
    assert normalize_track("voice") == "voiceover"
    assert normalize_track("video") == "video"
    assert can_write("unknown", "anything", "nobody")


def test_manifest_missing_invalid_and_yaml_loader(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> None:
    import hiob_data.ownership_ssot as ssot

    missing = tmp_path / "missing.yaml"
    monkeypatch.setattr(ssot, "manifest_path", lambda: missing)
    with pytest.raises(FileNotFoundError):
        load_ownership_manifest()

    manifest = tmp_path / "manifest.yaml"
    manifest.write_text("schema: test", encoding="utf-8")
    monkeypatch.setattr(ssot, "manifest_path", lambda: manifest)
    assert load_ownership_manifest()["schema"] == "test"
    manifest.write_text("not a mapping", encoding="utf-8")
    with pytest.raises(ValueError, match="mapping"):
        load_ownership_manifest()


def test_consent_validation_checks_actual_owner_list() -> None:
    assert_consent_log_owner_hermes({"shared": {"consent_log": {"create": ["hermes"]}}})
    for invalid in ({}, {"shared": {"consent_log": "legacy"}},
                    {"shared": {"consent_log": {"create": ["janus", "hermes"]}}}):
        with pytest.raises(AssertionError, match="Hermes"):
            assert_consent_log_owner_hermes(invalid)
