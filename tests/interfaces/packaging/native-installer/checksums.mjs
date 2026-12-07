import {test} from "node:test";
import assert from "node:assert/strict";
import {copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync} from "node:fs";
import {join} from "node:path";
import {spawnSync} from "node:child_process";
import {archive, digest, fixture, root} from "./fixtures.mjs";
const {version} = JSON.parse(readFileSync(join(root,"src/bindings/typescript/package.json"),"utf8"));

test("release checksums are computed from archives, not copied from claims",t=>{
    const f=fixture(t),a=archive(f),manifest=join(f.directory,"release.json"),output=join(f.directory,"SHA256SUMS");
    const file=a.path.split(/[\\/]/).pop();
    const row={platform:"linux-x86_64",file,sha256:digest(a.path)};
    const execute=()=>spawnSync(process.execPath,[join(root,"src/installer/_2_release/checksums.mjs"),manifest,output],{encoding:"utf8"});
    writeFileSync(manifest,JSON.stringify({version,platforms:[row]}));
    let result=execute();assert.equal(result.status,0,result.stderr);
    const expected=`${digest(a.path)}  ${file}\n`;
    assert.equal(readFileSync(output,"utf8"),expected);
    result=execute();assert.notEqual(result.status,0,"do not overwrite an existing checksum asset");
    assert.equal(readFileSync(output,"utf8"),expected);
    writeFileSync(manifest,JSON.stringify({version,platforms:[{...row,sha256:"0".repeat(64)}]}));
    result=execute();assert.notEqual(result.status,0);assert.match(result.stderr,/integrity mismatch/);
    writeFileSync(manifest,JSON.stringify({version,platforms:[row,row]}));
    result=execute();assert.notEqual(result.status,0);assert.match(result.stderr,/duplicate/);
});

test("checksum exporter follows the source SDK version without accepting another version",t=>{
    const f=fixture(t),a=archive(f),manifest=join(f.directory,"release.json"),output=join(f.directory,"SHA256SUMS");
    const scriptRoot=join(f.directory,"src/installer/_2_release"),sdk=join(f.directory,"src/bindings/typescript");
    mkdirSync(scriptRoot,{recursive:true});mkdirSync(sdk,{recursive:true});
    const script=join(scriptRoot,"checksums.mjs");
    copyFileSync(join(root,"src/installer/_2_release/checksums.mjs"),script);
    writeFileSync(join(sdk,"package.json"),JSON.stringify({version:"0.3.0"}));
    const row={platform:"linux-x86_64",file:a.path.split(/[\\/]/).pop(),sha256:digest(a.path)};
    const execute=version=>{
        writeFileSync(manifest,JSON.stringify({version,platforms:[row]}));
        return spawnSync(process.execPath,[script,manifest,output],{encoding:"utf8"});
    };
    const wrong=execute("0.2.0");assert.equal(wrong.status,1);assert.match(wrong.stderr,/0\.3\.0 release manifest/);
    assert.equal(existsSync(output),false);
    const right=execute("0.3.0");assert.equal(right.status,0,right.stderr);
    assert.equal(readFileSync(output,"utf8"),`${row.sha256}  ${row.file}\n`);
});
