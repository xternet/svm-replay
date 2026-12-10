"""Reconcile pinned release checksums, the bundle index and build provenance."""

import argparse
import json
import re
from pathlib import Path

from release_archive import digest


PLATFORMS = {f"{os}-{arch}" for os in ("linux", "macos", "windows") for arch in ("x86_64", "aarch64")}


def index(data: dict, platforms: set[str]) -> dict:
    rows = data["platforms"]
    mapped = {row["platform"]: row for row in rows}
    if len(rows) != len(platforms) or mapped.keys() != platforms:
        raise ValueError("release platform matrix differs")
    return mapped


def readback(root: Path, checksums_sha256: str, version: str, source: str, targets: list[str]) -> dict:
    checksums = root / "SHA256SUMS"
    if digest(checksums) != checksums_sha256:
        raise ValueError("release checksum file pin differs")
    expected = {}
    for line in checksums.read_text().splitlines():
        fields = re.fullmatch(r"([0-9a-f]{64})  ([A-Za-z0-9][A-Za-z0-9_.+-]*)", line)
        if fields is None or fields[2] in expected:
            raise ValueError("invalid or duplicate checksum entry")
        expected[fields[2]] = fields[1]

    def metadata(name):
        path = root / name
        if expected.get(name) != digest(path):
            raise ValueError(f"metadata checksum differs for {name}")
        return json.loads(path.read_bytes())

    release = metadata("release.json")
    provenance = metadata("BUILD-PROVENANCE.json")
    if (release["version"] != version or provenance["version"] != version
            or provenance["reviewedSourceCommit"] != source):
        raise ValueError("release version or reviewed source differs")
    # 0.3.x has no Intel Mac prebuilt. Retain the historical matrix for 0.2.0.
    platforms = PLATFORMS - {"macos-x86_64"} if version in {"0.3.0", "0.3.1"} else PLATFORMS
    selection, producers = index(release, platforms), index(provenance, platforms)
    checked = set(targets)
    if len(targets) != len(checked) or not checked <= platforms:
        raise ValueError("unsupported or duplicate archive verification target")
    pins = {}
    for target, row in sorted(selection.items()):
        producer = producers[target]
        filename = f"svm-replay-{version}-{target}.tar.gz"
        if row["file"] != filename or expected.get(filename) != row["sha256"]:
            raise ValueError(f"archive name or release checksum differs for {target}")
        if (producer["archiveSha256"] != row["sha256"] or producer["bundleSha256"] != row["bundleSha256"]
                or not re.fullmatch(r"[0-9a-f]{64}", row["bundleSha256"])):
            raise ValueError(f"bundle or archive pin differs between metadata for {target}")
        if type(row["bytes"]) is not int or row["bytes"] <= 0:
            raise ValueError(f"invalid archive byte count for {target}")
        if target in checked:
            path = root / filename
            if not path.is_file() or path.stat().st_size != row["bytes"] or digest(path) != row["sha256"]:
                raise ValueError(f"archive bytes differ for {target}")
        pins[target] = {"archiveSha256": row["sha256"], "bundleSha256": row["bundleSha256"],
                        "workerProducerCommit": producer["workerProducerCommit"],
                        "workerProducerRun": producer["workerProducerRun"]}
    return {"scope": "release metadata and selected archive bytes only", "version": version,
            "reviewedSourceCommit": source, "checksumsSha256": checksums_sha256, "platformPins": pins,
            "archiveBytesVerified": sorted(checked), "metadataOnly": sorted(platforms - checked)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--checksums-sha256", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--source", required=True)
    parser.add_argument("--archive", action="append", default=[], choices=sorted(PLATFORMS))
    args = parser.parse_args()
    print(json.dumps(readback(args.root, args.checksums_sha256, args.version, args.source, args.archive)))
