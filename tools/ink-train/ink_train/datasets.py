"""Pinned dataset downloads and guarded archive extraction.

Every download is HTTPS, size-capped and checked against a pinned SHA-256
before anything is extracted. Extraction rejects absolute paths, `..`,
links, special files, and archives over their entry or size caps, and
checks every entry before writing any.
"""

import hashlib
import shutil
import tarfile
import urllib.request
import zipfile
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from typing import BinaryIO

CACHE = Path(__file__).resolve().parent.parent / ".cache"
"""Download and extraction directory (git-ignored)."""
MAX_ENTRIES = 100_000
MAX_TOTAL = 2 * 1024**3
CHUNK = 1 << 20


@dataclass(frozen=True)
class Dataset:
    """A pinned download."""

    url: str
    sha256: str
    filename: str
    max_bytes: int
    max_entries: int = MAX_ENTRIES
    max_total: int = MAX_TOTAL


REGISTRY: dict[str, Dataset] = {
    # UJI Pen Characters v2, UCI dataset 177, CC BY 4.0.
    "uji": Dataset(
        url="https://archive.ics.uci.edu/static/public/177/uji+pen+characters+version+2.zip",
        sha256="0881b522911b99d9922820289441b50fd3d307f71cd7f9cc70e86872424a5f90",
        filename="uji2.zip",
        max_bytes=4 * 1024**2,
    ),
    # HASYv2, Zenodo record 259444, ODbL. 168k PNGs: above the default cap,
    # pinned by hash.
    "hasy": Dataset(
        url="https://zenodo.org/api/records/259444/files/HASYv2.tar.bz2/content",
        sha256="7c3ffe709e8c2b83f6ab7d8afc79f7b5f46421657981b1752d22a0ed0052aa2d",
        filename="HASYv2.tar.bz2",
        max_bytes=40 * 1024**2,
        max_entries=200_000,
    ),
    # EMNIST (NIST SD19 derivative), NIST's data terms; hash from two downloads.
    "emnist": Dataset(
        url="https://biometrics.nist.gov/cs_links/EMNIST/gzip.zip",
        sha256="fb9bb67e33772a9cc0b895e4ecf36d2cf35be8b709693c3564cea2a019fcda8e",
        filename="emnist-gzip.zip",
        max_bytes=600 * 1024**2,
    ),
}


class DatasetError(Exception):
    """A dataset could not be fetched or extracted."""


class HashMismatch(DatasetError):
    """A download does not match its pinned SHA-256."""


class UnsafeArchive(DatasetError):
    """An archive entry would escape or exceed the extraction limits."""


def _open(url: str) -> BinaryIO:
    return urllib.request.urlopen(url, timeout=60)  # noqa: S310 (https checked)


def download(ds: Dataset, target: Path, opener: Callable[[str], BinaryIO] = _open) -> Path:
    """Downloads `ds` to `target`, checking size and hash before keeping it."""
    if not ds.url.startswith("https://"):
        raise DatasetError(f"refusing non-https url {ds.url}")
    partial = target.with_name(target.name + ".part")
    digest = hashlib.sha256()
    size = 0
    try:
        with opener(ds.url) as src, open(partial, "wb") as dst:
            while chunk := src.read(CHUNK):
                size += len(chunk)
                if size > ds.max_bytes:
                    raise DatasetError(f"{ds.url} exceeds {ds.max_bytes} bytes")
                digest.update(chunk)
                dst.write(chunk)
        if digest.hexdigest() != ds.sha256:
            raise HashMismatch(f"{ds.url}: sha256 {digest.hexdigest()} != {ds.sha256}")
    except BaseException:
        partial.unlink(missing_ok=True)
        raise
    partial.replace(target)
    return target


def _check_name(name: str) -> None:
    path = PurePosixPath(name.replace("\\", "/"))
    if path.is_absolute() or name.startswith(("/", "\\")) or ".." in path.parts or ":" in name:
        raise UnsafeArchive(f"unsafe path {name!r}")


def _check_totals(count: int, total: int, max_entries: int, max_total: int) -> None:
    if count > max_entries:
        raise UnsafeArchive(f"more than {max_entries} entries")
    if total > max_total:
        raise UnsafeArchive(f"more than {max_total} bytes")


def _extract_zip(archive: Path, dest: Path, max_entries: int, max_total: int) -> None:
    with zipfile.ZipFile(archive) as z:
        infos = z.infolist()
        _check_totals(len(infos), sum(i.file_size for i in infos), max_entries, max_total)
        for info in infos:
            _check_name(info.filename)
            mode = info.external_attr >> 16
            if mode and (mode & 0o170000) not in (0, 0o100000, 0o040000):
                raise UnsafeArchive(f"link or special file {info.filename!r}")
        dest.mkdir(parents=True)
        for info in infos:
            z.extract(info, dest)


def _extract_tar(archive: Path, dest: Path, max_entries: int, max_total: int) -> None:
    with tarfile.open(archive) as t:
        members = []
        total = 0
        for m in t:
            members.append(m)
            total += m.size
            _check_totals(len(members), total, max_entries, max_total)
            _check_name(m.name)
            if not (m.isfile() or m.isdir()):
                raise UnsafeArchive(f"link or special file {m.name!r}")
        dest.mkdir(parents=True)
        t.extractall(dest, members=members, filter="data")


def extract(archive: Path, dest: Path, max_entries: int = MAX_ENTRIES, max_total: int = MAX_TOTAL) -> Path:
    """Extracts a zip or tar archive into the new directory `dest`."""
    if dest.exists():
        raise DatasetError(f"{dest} already exists")
    try:
        if zipfile.is_zipfile(archive):
            _extract_zip(archive, dest, max_entries, max_total)
        else:
            _extract_tar(archive, dest, max_entries, max_total)
    except BaseException:
        shutil.rmtree(dest, ignore_errors=True)
        raise
    return dest


def fetch(
    name: str,
    cache: Path = CACHE,
    registry: dict[str, Dataset] = REGISTRY,
    opener: Callable[[str], BinaryIO] = _open,
) -> Path:
    """Returns the extracted directory of dataset `name`, fetching it once."""
    ds = registry[name]
    if not ds.url.startswith("https://"):
        raise DatasetError(f"refusing non-https url {ds.url}")
    dest = cache / name
    if dest.is_dir():
        return dest
    cache.mkdir(parents=True, exist_ok=True)
    archive = cache / ds.filename
    if archive.exists():
        digest = hashlib.sha256()
        with open(archive, "rb") as f:
            while chunk := f.read(CHUNK):
                digest.update(chunk)
        if digest.hexdigest() != ds.sha256:
            raise HashMismatch(f"cached {archive} does not match its pinned sha256")
    else:
        download(ds, archive, opener)
    return extract(archive, dest, ds.max_entries, ds.max_total)


if __name__ == "__main__":
    import sys

    for n in sys.argv[1:] or list(REGISTRY):
        print(n, fetch(n))
