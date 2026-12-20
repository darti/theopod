"""Tests for the pinned downloads and the guarded extraction."""

import io
from pathlib import Path

import pytest

from ink_train import datasets

FIXTURES = Path(__file__).parent / "fixtures"


def test_fetch_rejects_bad_hash(tmp_path):
    registry = {
        "x": datasets.Dataset(
            url="https://example.invalid/x.zip",
            sha256="0" * 64,
            filename="x.zip",
            max_bytes=1024,
        )
    }
    with pytest.raises(datasets.HashMismatch):
        datasets.fetch("x", cache=tmp_path, registry=registry, opener=lambda url: io.BytesIO(b"data"))
    assert list(tmp_path.iterdir()) == []


def test_fetch_rejects_plain_http(tmp_path):
    registry = {"x": datasets.Dataset("http://example.invalid/x", "0" * 64, "x", 1024)}
    with pytest.raises(datasets.DatasetError):
        datasets.fetch("x", cache=tmp_path, registry=registry, opener=lambda url: io.BytesIO(b""))


def test_extract_rejects_parent_paths(tmp_path):
    with pytest.raises(datasets.UnsafeArchive):
        datasets.extract(FIXTURES / "evil.zip", tmp_path / "out")
    assert not (tmp_path / "evil.txt").exists()
    assert not (tmp_path / "out" / "good.txt").exists()


def test_extract_rejects_links(tmp_path):
    with pytest.raises(datasets.UnsafeArchive):
        datasets.extract(FIXTURES / "evil.tar", tmp_path / "out")
    assert not (tmp_path / "out" / "good.txt").exists()


def test_extract_rejects_too_many_entries(tmp_path):
    with pytest.raises(datasets.UnsafeArchive):
        datasets.extract(FIXTURES / "evil.zip", tmp_path / "out", max_entries=1)
