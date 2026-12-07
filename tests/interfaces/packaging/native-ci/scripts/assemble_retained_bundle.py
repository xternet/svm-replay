"""Carry forward a pinned native 0.2.0 bundle and add a same-target v4-4 pair."""

import argparse
import json
import shutil
from pathlib import Path, PurePosixPath

from release_archive import digest
from reuse_provenance import verify_bundle


LEGACY_FAMILIES = {"v2-2", "v2-3", "v3-0", "v3-1", "v4-0", "v4-1", "v4-2"}
DEMO = {"demo/manifest.json", "demo/request.json"}


def read_input(root: Path, manifest: dict, families: set[str], extra: set[str]):
    if manifest["schema"] != "svm-replay-bundle/v1" or manifest["catalog"] != "catalog.json":
        raise ValueError("unsupported input bundle identity")
    files = {row["path"]: row for row in manifest["files"]}
    catalog = json.loads((root / "catalog.json").read_bytes())
    refs = {row["family"]: row for row in catalog["workers"]}
    captures = {row["worker"]["family"]: row for row in catalog["captureWorkers"]}
    if (len(catalog["workers"]) != len(families) or len(catalog["captureWorkers"]) != len(families)
            or refs.keys() != families or captures.keys() != families):
        raise ValueError("input worker families differ")
    workers = set()
    for family, ref in refs.items():
        role = captures[family]
        capture = role["worker"]
        if role["referenceSha256"] != ref["sha256"] or capture["executorSourceId"] != ref["executorSourceId"]:
            raise ValueError(f"input capture binds another reference for {family}")
        for descriptor in (ref, capture):
            name = descriptor["file"]
            if (PurePosixPath(name).parent != PurePosixPath("workers") or "\\" in name or name in workers
                    or not files[name]["executable"] or files[name]["sha256"] != descriptor["sha256"]):
                raise ValueError(f"input worker file or pin differs for {family}")
            workers.add(name)
    cli = "bin/svm-replay.exe" if catalog["platform"]["os"] == "windows" else "bin/svm-replay"
    if manifest["binary"] != cli or not files[cli]["executable"] or files.keys() != workers | extra | {cli, "catalog.json"}:
        raise ValueError("input bundle inventory differs")
    return catalog, files, workers


def assemble(legacy: Path, legacy_pin: str, addon: Path, addon_pin: str, output: Path) -> dict:
    legacy, addon = (path.resolve(strict=True) for path in (legacy, addon))
    if any(digest(root / "bundle.json") != pin for root, pin in ((legacy, legacy_pin), (addon, addon_pin))):
        raise ValueError("input bundle manifest pin differs")
    old, new = verify_bundle(legacy), verify_bundle(addon)
    if old["version"] != "0.2.0":
        raise ValueError("legacy worker producer bundle must be 0.2.0")
    old_catalog, old_files, old_workers = read_input(legacy, old, LEGACY_FAMILIES, DEMO)
    new_catalog, new_files, new_workers = read_input(addon, new, {"v4-4"}, set())
    if (old_catalog["platform"] != new_catalog["platform"] or old_catalog["schema"] != new_catalog["schema"]
            or old_workers & new_workers):
        raise ValueError("native platform, catalog schema or worker names differ")

    output.mkdir()
    files = []
    for root, rows, selected in ((legacy, old_files, old_workers | DEMO),
                                 (addon, new_files, new_workers | {new["binary"]})):
        for name in sorted(selected):
            dest = output / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(root / name, dest)
            files.append(rows[name])
    catalog = output / "catalog.json"
    catalog.write_text(json.dumps({**old_catalog, "workers": old_catalog["workers"] + new_catalog["workers"],
                                   "captureWorkers": old_catalog["captureWorkers"] + new_catalog["captureWorkers"]},
                                  sort_keys=True, separators=(",", ":")))
    files.append({"path": catalog.name, "bytes": catalog.stat().st_size, "executable": False,
                  "sha256": digest(catalog)})
    bundle = output / "bundle.json"
    bundle.write_text(json.dumps({**new, "files": files}, sort_keys=True, separators=(",", ":")))
    verify_bundle(output)
    return {"scope": "assembly only", "legacyBundleSha256": legacy_pin, "addonBundleSha256": addon_pin,
            "bundleSha256": digest(bundle), "legacyWorkers": len(old_workers), "addedWorkers": len(new_workers),
            "platform": new_catalog["platform"], "version": new["version"]}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--legacy", type=Path, required=True)
    parser.add_argument("--legacy-sha256", required=True)
    parser.add_argument("--addon", type=Path, required=True)
    parser.add_argument("--addon-sha256", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(assemble(args.legacy, args.legacy_sha256, args.addon, args.addon_sha256, args.output)))
