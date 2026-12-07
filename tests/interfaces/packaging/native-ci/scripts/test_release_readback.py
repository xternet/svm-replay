import json
import tempfile
import unittest
from pathlib import Path

from release_archive import digest
from release_readback import readback


LEGACY = {"linux-x86_64", "linux-aarch64", "macos-x86_64", "macos-aarch64",
          "windows-x86_64", "windows-aarch64"}
FIVE = LEGACY - {"macos-x86_64"}
SOURCE = "1" * 40


def fixture(root, version, platforms, producer_platforms=None):
    rows, producers, paths = [], [], []
    for target in sorted(platforms):
        archive = root / f"svm-replay-{version}-{target}.tar.gz"
        archive.write_bytes(f"synthetic release archive: {target}\n".encode())
        archive_sha = digest(archive)
        bundle_sha = "2" * 64
        rows.append({"platform": target, "file": archive.name, "sha256": archive_sha,
                     "bytes": archive.stat().st_size, "bundleSha256": bundle_sha})
        if producer_platforms is None or target in producer_platforms:
            producers.append({"platform": target, "archiveSha256": archive_sha,
                              "bundleSha256": bundle_sha, "workerProducerCommit": SOURCE,
                              "workerProducerRun": 1})
        paths.append(archive)
    for name, metadata in (
        ("release.json", {"version": version, "platforms": rows}),
        ("BUILD-PROVENANCE.json", {"version": version, "reviewedSourceCommit": SOURCE,
                                  "platforms": producers}),
    ):
        path = root / name
        path.write_text(json.dumps(metadata))
        paths.append(path)
    checksums = root / "SHA256SUMS"
    checksums.write_text("".join(f"{digest(path)}  {path.name}\n" for path in paths))
    return digest(checksums)


class ReadbackTests(unittest.TestCase):
    def test_030_accepts_the_five_targets_and_separates_metadata_only(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            pin = fixture(root, "0.3.0", FIVE)
            proof = readback(root, pin, "0.3.0", SOURCE, ["macos-aarch64"])
            self.assertEqual(set(proof["platformPins"]), FIVE)
            self.assertEqual(proof["archiveBytesVerified"], ["macos-aarch64"])
            self.assertEqual(set(proof["metadataOnly"]), FIVE - {"macos-aarch64"})

    def test_030_rejects_an_intel_mac_archive_request(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            pin = fixture(root, "0.3.0", FIVE)
            with self.assertRaisesRegex(ValueError, "unsupported or duplicate archive verification target"):
                readback(root, pin, "0.3.0", SOURCE, ["macos-x86_64"])

    def test_manifest_and_provenance_must_each_match_the_version_matrix(self):
        bad = [
            ("0.3.0", LEGACY, LEGACY),
            ("0.3.0", FIVE - {"windows-aarch64"}, FIVE),
            ("0.3.0", FIVE, FIVE - {"windows-aarch64"}),
            ("0.2.0", FIVE, FIVE),
        ]
        for version, release, provenance in bad:
            with self.subTest(version=version, release=release, provenance=provenance), \
                    tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                pin = fixture(root, version, release, provenance)
                with self.assertRaisesRegex(ValueError, "release platform matrix differs"):
                    readback(root, pin, version, SOURCE, [])

    def test_020_retains_intel_mac_and_checks_archive_bytes(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            pin = fixture(root, "0.2.0", LEGACY)
            target = "macos-x86_64"
            proof = readback(root, pin, "0.2.0", SOURCE, [target])
            self.assertEqual(set(proof["platformPins"]), LEGACY)
            self.assertEqual(proof["archiveBytesVerified"], [target])
            archive = root / f"svm-replay-0.2.0-{target}.tar.gz"
            archive.write_bytes(b"corrupt")
            with self.assertRaisesRegex(ValueError, "archive bytes differ"):
                readback(root, pin, "0.2.0", SOURCE, [target])
