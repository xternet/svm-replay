"""Build only the frozen 0.3.1 coordinator. Worker bundles are packed off-runner."""
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/interfaces/packaging/native-ci/scripts"))
from native_host import require_binary_arch, require_glibc_version, require_native_host

PAYLOAD = "66bb96cc1a226b197a750b2cfb311bac57dfb9bc"
E5_RUN = "47921792679"
# 0.3.1 moves yanked serde, pin-project-lite and yoke-derive lock rows; workers are unchanged.
LOCK_SHA256 = "b01e953fca7a29e58873bb4b82ff146cf0654ebe5b3320fb719e31d2ce377e10"
FORMS = ("-v", "-V", "--version", "-version", "--v", "--V", "version")


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True, timeout=30).strip()


def build(target):
    host_os = {"linux": "linux", "darwin": "macos", "win32": "windows"}[sys.platform]
    expected_os, arch = target.split("-", 1)
    require(expected_os == host_os, "runner OS does not match the target")
    require(os.environ["E5_SOURCE_RUN"] == E5_RUN, "unexpected worker provenance")
    head = read("git", "rev-parse", "HEAD")
    require(head == os.environ["GITHUB_SHA"], "checkout differs from the dispatched commit")
    subprocess.run(["git", "merge-base", "--is-ancestor", PAYLOAD, head], cwd=ROOT, check=True, timeout=30)
    changed = read("git", "diff", "--name-only", PAYLOAD, head).splitlines()
    tests_only = ("tests/", "src/bindings/typescript/tests/")
    non_product = (".github/", "examples/ci/", *tests_only)
    cli_only = ("src/cli/", "src/installer/", "docs/")
    # Reviewed throttle diagnostics live in the coordinator/SDK, not in worker sources.
    throttle_diagnostics = {
        "src/engine/_5_finalize/_3_job/_1_incomplete/_0_implementation.rs",
        "src/engine/_shared/_12_sources/_0_alchemy/_3_transport/_0_implementation.rs",
        "src/engine/_shared/_12_sources/_0_alchemy/_5_post/_0_implementation.rs",
        "src/engine/_shared/_12_sources/_10_txlab/mod.rs",
        "src/engine/_shared/_12_sources/_10_txlab/tests.rs",
        "src/engine/_shared/_12_sources/_10_txlab/_1_response/mod.rs",
        "src/engine/_shared/_12_sources/_10_txlab/_1_response/_0_implementation.rs",
        "src/engine/_shared/_12_sources/_10_txlab/_1_response/tests.rs",
        "src/engine/_shared/_12_sources/_10_txlab/_2_rejection/mod.rs",
        "src/engine/_shared/_12_sources/_10_txlab/_2_rejection/_0_implementation.rs",
        "src/engine/_shared/_12_sources/_9_failure/_0_implementation.rs",
        "src/bindings/typescript/src/client.ts",
        "src/bindings/typescript/src/process.ts",
        "src/bindings/typescript/src/session.ts",
        "src/bindings/typescript/src/signature.ts",
    }
    reviewed_guides = {
        "README.md", "CHANGELOG.md", "CONTRIBUTING.md", "SECURITY.md",
        "examples/historical/slot-start-overrides.json",
        "examples/historical/slot-start-payload.json",
    }
    # 0.3.1: serde pin and release version only.
    release_manifests = {
        "Cargo.toml", "Cargo.lock", "src/engine/Cargo.toml", "src/protocol/Cargo.toml", "src/store/Cargo.toml",
        "src/bindings/typescript/package.json", "src/bindings/typescript/package-lock.json",
        "examples/package-lock.json", "install.sh", "install.ps1",
    }
    retired_root_guide = "AGENTS.md"
    require(all(f.startswith(non_product + cli_only) or f in throttle_diagnostics
                or f in reviewed_guides or f in release_manifests
                or (f == retired_root_guide and not (ROOT / f).exists())
                for f in changed), "candidate changes more than CLI, docs or qualification inputs")
    product = head if any(not f.startswith(non_product) for f in changed) else PAYLOAD
    lock_file = ROOT / "Cargo.lock"
    lock_pin = sha(lock_file)
    require(lock_pin == LOCK_SHA256, "checkout Cargo.lock differs")

    suffix = {"linux": "unknown-linux-gnu", "macos": "apple-darwin", "windows": "pc-windows-msvc"}[host_os]
    tool = f"1.94.0-{arch}-{suffix}"
    subprocess.run(["rustup", "toolchain", "install", tool, "--profile", "minimal"],
                   cwd=ROOT, check=True, timeout=600)
    info = read("rustc", f"+{tool}", "-vV")
    host = require_native_host(info, sys.platform, platform.machine(), os.environ["RUNNER_ARCH"])
    require(host == f"{arch}-{suffix}", "native toolchain does not match requested target")
    if host_os == "linux":
        require(os.confstr("CS_GNU_LIBC_VERSION") == "glibc 2.35", "native Linux requires Jammy")

    with tempfile.TemporaryDirectory(prefix="svm-e6-", dir=os.environ["RUNNER_TEMP"]) as scratch:
        base = ["cargo", f"+{tool}"]
        env = dict(os.environ, CARGO_TARGET_DIR=scratch)
        subprocess.run(base + ["fetch", "--locked", "--target", host], cwd=ROOT, env=env,
                       check=True, timeout=900)
        common = ["--offline", "--locked", "--release", "--jobs", "4", "-p", "svm-replay"]
        subprocess.run(base + ["build"] + common + ["--bin", "svm-replay"],
                       cwd=ROOT, env=env, check=True, timeout=900)
        subprocess.run(base + ["test"] + common + ["--test", "version_cli", "--", "--test-threads=1"],
                       cwd=ROOT, env=env, check=True, timeout=180)
        name = "svm-replay.exe" if host_os == "windows" else "svm-replay"
        binary = Path(scratch) / "release" / name
        require_binary_arch(binary, host_os, arch)
        glibc = require_glibc_version(read("readelf", "--version-info", str(binary))) if host_os == "linux" else None
        for form in FORMS:
            result = subprocess.run([binary, form], cwd=scratch, check=True, capture_output=True,
                                    text=True, timeout=30)
            require(result.stdout == "svm-replay 0.3.1\n" and not result.stderr,
                    f"installed-version spelling failed: {form}")
        require(sha(lock_file) == lock_pin, "build changed Cargo.lock")
        out = ROOT / "coordinator-output"
        out.mkdir()
        shutil.copy2(binary, out / name)
        (out / "coordinator.json").write_text(json.dumps({
            "schema": "svm-replay-coordinator-ci/v1", "target": target,
            "workflowCommit": head, "sourceCommit": product, "workerRun": int(E5_RUN),
            "version": "0.3.1", "file": name, "sha256": sha(binary), "bytes": binary.stat().st_size,
            "cargoLockSha256": lock_pin, "nativeCompilerHost": host, "requiredGlibcMax": glibc,
            "versionForms": FORMS, "scope": "Native coordinator only; no worker build or bundle install",
        }, indent=2) + "\n")
        (out / "rust-version.txt").write_text(info + "\n")
        (out / "SHA256SUMS").write_text("".join(
            f"{sha(path)}  {path.name}\n" for path in sorted(out.iterdir())))


if __name__ == "__main__":
    (selected,) = sys.argv[1:]
    build(selected)
