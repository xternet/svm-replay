import { test } from "node:test";
import assert from "node:assert/strict";
import { cp, mkdtemp, writeFile, rm, symlink } from "node:fs/promises";
import { spawnSync } from "node:child_process";
import { fileURLToPath, pathToFileURL } from "node:url";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createHash } from "node:crypto";
import * as installer from "../install.mjs";
const {selectPlatform, inspectRelease, validateArchivePaths} = installer;
const {version} = (await import("../package.json", {with: {type: "json"}})).default;

test("installer accepts the qualified Ubuntu 22.04 libc baseline and refuses older or musl", () => {
    for (const version of ["2.35", "2.39", "2.41"]) {
        assert.doesNotThrow(() => installer.requireGlibc(version));
    }
    for (const version of [undefined, "2.34", "2.17", "1.99"]) {
        assert.throws(() => installer.requireGlibc(version), /glibc >=2.35/);
    }
});

test("installer selects only native qualified OS/CPU pairs", () => {
    assert.equal(selectPlatform("linux", "x64"), "linux-x86_64");
    assert.equal(selectPlatform("darwin", "arm64"), "macos-aarch64");
    assert.equal(selectPlatform("win32", "arm64"), "windows-aarch64");
    assert.throws(() => selectPlatform("linux", "ia32"), /unsupported/);
});

test("archive paths reject traversal, alternate roots and ambiguous names", () => {
    validateArchivePaths("bundle/\nbundle/bin/svm-replay\nLICENSE\nruntime-sources/Cargo.toml\n");
    validateArchivePaths("bundle/\r\nbundle/bin/svm-replay.exe\r\nLICENSE\r\n");
    for (const entry of ["../escape", "/absolute", "bundle/../escape", "bundle/a\\b", "bundle/a b", "another/file", "bundle/C:evil"]) {
        assert.throws(() => validateArchivePaths(entry + "\n"), /unsafe/);
    }
});

test("release pin is mandatory and platform metadata is confined", async () => {
    const dir = await mkdtemp(join(tmpdir(), "svm-install-test-"));
    try {
        const path = join(dir, "release.json");
        const raw = JSON.stringify({version, platforms:[{platform:"linux-x86_64",file:"native.tar.gz",sha256:"1".repeat(64),bundleSha256:"2".repeat(64)}]});
        await writeFile(path, raw);
        await assert.rejects(inspectRelease(path, "0".repeat(64), "linux-x86_64"), /integrity/);
        const pin = createHash("sha256").update(raw).digest("hex");
        assert.equal((await inspectRelease(path, pin, "linux-x86_64")).file, "native.tar.gz");
        await assert.rejects(inspectRelease(path, pin, "windows-x86_64"), /not included/);
    } finally { await rm(dir, {recursive:true}); }
});

test("release manifest version must match the installed SDK package", async () => {
    const dir = await mkdtemp(join(tmpdir(), "svm-install-version-"));
    try {
        for (const name of ["install.mjs", "installation.mjs", "dist"]) {
            await cp(new URL(`../${name}`, import.meta.url), join(dir, name), {recursive: true});
        }
        await writeFile(join(dir, "package.json"), JSON.stringify({type: "module", version: "0.3.0"}));
        const {inspectRelease: inspect} = await import(pathToFileURL(join(dir, "install.mjs")));
        const path = join(dir, "release.json");
        const target = {platform: "linux-x86_64", file: "native.tar.gz",
            sha256: "1".repeat(64), bundleSha256: "2".repeat(64)};
        const saved = async version => {
            const raw = JSON.stringify({version, platforms: [target]});
            await writeFile(path, raw);
            return createHash("sha256").update(raw).digest("hex");
        };
        assert.deepEqual(await inspect(path, await saved("0.3.0"), target.platform), target);
        await assert.rejects(inspect(path, await saved("0.2.0"), target.platform), /unsupported release manifest/);
    } finally { await rm(dir, {recursive: true}); }
});

// npm installs bin entries as symlinks on Linux and macOS; Windows uses .cmd shims that call the real file.
test("the installer runs when started through npm's bin symlink", {skip: process.platform === "win32"}, async () => {
    const dir = await mkdtemp(join(tmpdir(), "svm-install-bin-"));
    try {
        const link = join(dir, "svm-replay-install");
        await symlink(fileURLToPath(new URL("../install.mjs", import.meta.url)), link);
        const result = spawnSync(process.execPath, [link, "--help"], {encoding: "utf8"});
        assert.equal(result.status, 0);
        assert.match(result.stdout, /svm-replay-install --release/);
    } finally { await rm(dir, {recursive: true}); }
});
