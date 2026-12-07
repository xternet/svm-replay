import {test} from "node:test";
import assert from "node:assert/strict";
import {readdirSync, readFileSync} from "node:fs";
import {join} from "node:path";
import {root} from "./fixtures.mjs";

test("native installer entries stay thin and use numbered platform owners",()=>{
    assert.deepEqual(readdirSync(join(root,"src/installer")).sort(),["_0_unix","_1_windows","_2_release"]);
    for(const file of ["install.sh","install.ps1"]){
        const text=readFileSync(join(root,file),"utf8");
        assert.ok(text.trimEnd().split("\n").length<=50,file);
        assert.match(text,/src\/installer\//);
        assert.doesNotMatch(text,/npm|node |cargo |rustup|ExecutionPolicy|Unblock-File/);
    }
    for(const file of ["_0_unix/main.sh","_0_unix/_0_archive.sh","_0_unix/_1_install.sh",
        "_1_windows/main.ps1","_1_windows/_0_archive.ps1","_1_windows/_1_install.ps1"]){
        const text=readFileSync(join(root,"src/installer",file),"utf8");
        assert.ok(text.trimEnd().split("\n").length<=200,file);
        assert.doesNotMatch(text,/npm|node |cargo |rustup|ExecutionPolicy|Unblock-File/);
    }
});

test("the first quick-start example replays a transaction without provider flags",()=>{
    const readme=readFileSync(join(root,"README.md"),"utf8").replace(/\r\n/g,"\n");
    const example=readme.match(/```(\w+)\n([\s\S]*?)```/);
    assert.ok(example,"the README needs a replay example");
    assert.equal(example[1],"sh");
    assert.match(example[2].trim(),/^svm-replay --tx [1-9A-HJ-NP-Za-km-z]{64,88}$/);
});

test("the README shows version-matched native installers and offline demos",()=>{
    const readme=readFileSync(join(root,"README.md"),"utf8").replace(/\r\n/g,"\n");
    const {version}=JSON.parse(readFileSync(join(root,"src/bindings/typescript/package.json"),"utf8"));
    const base=`https://raw.githubusercontent.com/xternet/svm-replay/v${version}`;
    const install=readme.split(`## Install ${version}\n`)[1];
    assert.ok(install,"the README needs the current release install section");
    const section=install.split("\n## ")[0];
    const commands=section.match(/```sh\n([\s\S]*?)```/)?.[1];
    assert.ok(commands,"Unix needs its own native installer commands");
    assert.ok(commands.includes(`curl -fsSL ${base}/install.sh | sh`));
    assert.match(commands,/svm-replay demo/);
    assert.doesNotMatch(commands,/npm install|cargo (?:install|add)/);
    const windows=section.match(/```powershell\n([\s\S]*?)```/)?.[1];
    assert.ok(windows,"Windows PowerShell needs its own quick-start commands");
    assert.ok(windows.includes(`${base}/install.ps1`));
    assert.match(windows,/\$env:LOCALAPPDATA\\svm-replay\\bin/);
    assert.match(windows,/svm-replay demo/);
    assert.doesNotMatch(windows,/ExecutionPolicy|Unblock-File|npm install|cargo (?:install|add)/);
    assert.match(section,/offline demo require neither a compiler nor an API key/);
    assert.ok(section.includes(`npm install @xternet/svm-replay@${version}`));
    assert.ok(section.includes(`cargo add svm-replay-engine@${version}`));
    assert.match(section,/with a matching native bundle/);
});
