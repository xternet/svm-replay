"""Fail when Cargo.lock or an exact Cargo.toml pin names a yanked crates.io version."""

import argparse
import json
import re
import sys
import urllib.request
from pathlib import Path


CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
INDEX = "https://index.crates.io"
USER_AGENT = "cargo-yanked-check/1"


def locked(lock: str) -> set[tuple[str, str]]:
    found = set()
    for block in lock.split("[[package]]")[1:]:
        fields = dict(re.findall(r'^(name|version|source) = "([^"]+)"$', block, re.M))
        if fields.get("source") == CRATES_IO:
            found.add((fields["name"], fields["version"]))
    return found


def pinned(manifest: str) -> set[tuple[str, str]]:
    found = set()
    for line in manifest.splitlines():
        row = re.match(r'\s*([A-Za-z0-9_-]+)\s*=\s*(?:"=([^"]+)"|\{(.*)\})', line)
        if row is None:
            continue
        name, version, table = row.groups()
        if table is not None:
            if re.search(r'\b(path|git)\s*=', table):
                continue
            exact = re.search(r'\bversion\s*=\s*"=([^"]+)"', table)
            version = exact[1] if exact else None
            name = (re.search(r'\bpackage\s*=\s*"([^"]+)"', table) or [None, name])[1]
        if version:
            found.add((name, version))
    return found


def index_path(name: str) -> str:
    name = name.lower()
    if len(name) <= 2:
        return f"{len(name)}/{name}"
    if len(name) == 3:
        return f"3/{name[0]}/{name}"
    return f"{name[:2]}/{name[2:4]}/{name}"


def fetch(name: str) -> str:
    request = urllib.request.Request(f"{INDEX}/{index_path(name)}", headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(request, timeout=30) as response:
        return response.read().decode()


def problems(wanted: set[tuple[str, str]], read=fetch) -> list[str]:
    found = []
    for name in sorted({name for name, _ in wanted}):
        rows = {row["vers"]: row["yanked"] for row in map(json.loads, read(name).splitlines()) if row}
        for version in sorted(version for crate, version in wanted if crate == name):
            if version not in rows:
                found.append(f"{name} {version}: not on crates.io")
            elif rows[version]:
                found.append(f"{name} {version}: yanked")
    return found


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lock", type=Path, required=True)
    parser.add_argument("manifests", type=Path, nargs="+")
    args = parser.parse_args()
    wanted = locked(args.lock.read_text())
    for manifest in args.manifests:
        wanted |= pinned(manifest.read_text())
    found = problems(wanted)
    for line in found:
        print(line, file=sys.stderr)
    print(f"checked {len(wanted)} crates.io versions: {len(found)} yanked or missing")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
