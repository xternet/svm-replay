"""One host-native bundle install, version check and pinned offline demo."""

import argparse
import hashlib
import json
import os
import platform
import sys
import time
from pathlib import Path

from native_host import ARCHES, require_binary_arch
from probe import command


def sha(path: Path) -> str:
    hasher = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def qualify(bundle_path: Path, bundle_pin: str, version: str, output: Path, timeout: int) -> dict:
    if timeout <= 0:
        raise ValueError("positive smoke timeout required")
    deadline = time.monotonic() + timeout
    bundle_path = bundle_path.resolve(strict=True)
    if sha(bundle_path) != bundle_pin:
        raise ValueError("bundle manifest pin differs")
    bundle = json.loads(bundle_path.read_bytes())
    system = {"linux": "linux", "darwin": "macos", "win32": "windows"}[sys.platform]
    arch = ARCHES[platform.machine()]
    name = "bin/svm-replay.exe" if system == "windows" else "bin/svm-replay"
    if bundle["binary"] != name or bundle["version"] != version:
        raise ValueError("bundle version or CLI path differs")
    cli = bundle_path.parent / name
    entry, = [row for row in bundle["files"] if row["path"] == name and row["executable"]]
    if cli.resolve() != cli or sha(cli) != entry["sha256"]:
        raise ValueError("bundle CLI path or pin differs")
    require_binary_arch(cli, system, arch)

    output = output.resolve()
    output.mkdir()
    checks = []

    def run(label, *args):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise RuntimeError(f"smoke deadline reached before {label}")
        stdout = output / f"{label}.stdout"
        status = command([str(arg) for arg in args], output, output / f"{label}.stderr",
                         remaining, os.environ.copy(), stdout=stdout)
        checks.append({"check": label, **status, "stdoutSha256": sha(stdout)})
        if status["status"] != "PASS":
            raise RuntimeError(f"{label} {status['status']}; see {output}")
        return stdout.read_text()

    installed = output / "installed"
    install = json.loads(run("bundle-install", cli, "bundle", "install", "--bundle", bundle_path,
                             "--bundle-sha256", bundle_pin, "--output", installed))
    installed_cli = installed / name
    if (install["outcome"] != "COMPLETED" or install["bundleSha256"] != bundle_pin
            or sha(installed / "bundle.json") != bundle_pin or sha(installed_cli) != entry["sha256"]):
        raise ValueError("installed candidate identity differs")
    if run("installed-version", installed_cli, "--version").strip() != f"svm-replay {version}":
        raise ValueError("installed version differs")

    expected = json.loads((installed / "demo/manifest.json").read_bytes())
    demo = json.loads(run("offline-demo", installed_cli, "demo", "--example", "default", "--json",
                          "--data-dir", output / "demo-data"))
    receipt = demo["receipt"]
    expected_hash = expected["expectedOutputSha256"]
    demo_file = (Path(demo["receiptPath"]).parent / receipt["output"]["file"]).resolve(strict=True)
    if (demo["outcome"] != "COMPLETED" or demo["matched"] is not True
            or demo["execution"] != "fresh-offline-supplied-state" or demo["caseId"] != expected["caseId"]
            or receipt["currentStateFallback"] is not False or receipt["verification"]["status"] != "PASS"
            or receipt["controlVerification"]["status"] != "PASS" or receipt["output"]["sha256"] != expected_hash
            or not demo_file.is_relative_to(output / "demo-data") or sha(demo_file) != expected_hash):
        raise ValueError("pinned offline demo did not verify")
    proof = {"status": "PASS", "scope": "native install/version/offline demo smoke only",
             "platform": f"{system}-{arch}", "version": version, "bundleSha256": bundle_pin,
             "binarySha256": entry["sha256"], "demoCase": demo["caseId"],
             "demoOutputSha256": expected_hash, "checks": checks}
    (output / "summary.json").write_text(json.dumps(proof, indent=2) + "\n")
    return proof


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, required=True)
    parser.add_argument("--bundle-sha256", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--timeout", type=int, required=True)
    args = parser.parse_args()
    print(json.dumps(qualify(args.bundle, args.bundle_sha256, args.version, args.output, args.timeout)))
