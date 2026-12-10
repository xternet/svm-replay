import {test} from "node:test";
import assert from "node:assert/strict";
import {resolve} from "node:path";
import {verifySlotStartCompletion} from "../dist/signature-output.js";
import {signatureArgs} from "../dist/signature.js";

const replace={transactionBase64:"AQID"};

test("slot-start SDK selects exactly one safe slot and requires a replacement",()=>{
    const args=signatureArgs({slotStart:451500016,replace},"out");
    assert.deepEqual(args,["--slot-start","451500016","--out","out","--replace",JSON.stringify(replace)]);
    for(const input of [{slotStart:0,replace},{slotStart:2**53,replace},{slotStart:1.5,replace},{slotStart:1},
        {slotStart:1,replace,append:replace},{slotStart:1,replace,tx:"1".repeat(64)}]){
        assert.throws(()=>signatureArgs(input,"out"),e=>e.code==="INVALID_REQUEST");
    }
});


test("slot-start SDK binds the boundary and treats completed simulations as non-historical",()=>{
    const boundary={kind:"slot-start",slot:451500016,parentSlot:451500014,transactionIndex:0};
    const receipt={scope:"slot-start-synthetic-payload/v1",replayBoundary:boundary,prefixTransactionsExecuted:0,
        originalControl:{status:"NOT_APPLICABLE"}, verification:{status:"NOT_APPLICABLE"},
        bankInitialization:{verification:{status:"INITIALIZED"}}};
    const result={replayBoundary:boundary,prefixTransactionsExecuted:0,original:null,originalControl:receipt.originalControl};
    verifySlotStartCompletion(receipt,result,boundary.slot);
    for(const bad of [{verification:{status:"PASS"}},{prefixTransactionsExecuted:1},
        {replayBoundary:{...boundary,slot:boundary.slot+1}},{replayBoundary:{...boundary,parentSlot:boundary.slot}},
        {bankInitialization:{verification:{status:"PASS"}}}]){
        assert.throws(()=>verifySlotStartCompletion({...receipt,...bad},result,boundary.slot),e=>e.code==="RECEIPT_INTEGRITY");
    }
    assert.throws(()=>verifySlotStartCompletion(receipt,{...result,original:{}},boundary.slot),e=>e.code==="RECEIPT_INTEGRITY");
});


test("batch has an explicit independent selector and cannot be mistaken for an ordered replacement",()=>{
    const batch=[replace,{transactionBase64:"AQIE",stateOverrides:[]}];
    assert.deepEqual(signatureArgs({slotStart:451500016,batch},"out"),
        ["--slot-start","451500016","--out","out","--batch",JSON.stringify(batch)]);
    for(const input of [{slotStart:1,batch,replace},{slotStart:1,batch,overrides:[]},{tx:"1".repeat(64),batch}])
        assert.throws(()=>signatureArgs(input,"out"),e=>e.code==="INVALID_REQUEST");
});


test("batch completion rejects a variant forked from a different starting state",()=>{
    const replayBoundary={kind:"slot-start",slot:451500016,parentSlot:451500014,transactionIndex:0};
    const originalControl={status:"NOT_APPLICABLE"};
    const scope="slot-start-independent-batch/v1";
    const receipt={scope,replayBoundary,prefixTransactionsExecuted:0,originalControl,verification:originalControl,
        bankInitialization:{verification:{status:"INITIALIZED"}}};
    const initialStateSha256="a".repeat(64);
    const variants=[0,1,2].map(variantIndex=>({variantIndex,pins:{initialStateSha256},whatIf:{transactions:[{status:"ok"}]}}));
    const result={replayBoundary,prefixTransactionsExecuted:0,original:null,originalControl,initialStateSha256,variants};
    verifySlotStartCompletion(receipt,result,replayBoundary.slot,"batch");
    const bad=structuredClone(result);
    bad.variants[1].pins.initialStateSha256="b".repeat(64);
    assert.throws(()=>verifySlotStartCompletion(receipt,bad,replayBoundary.slot,"batch"),e=>e.code==="RECEIPT_INTEGRITY");
});


test("same-Bank round trip uses its own selector and refuses other payload or override options",()=>{
    const roundTrip={path:"/round-trip.json"};
    assert.deepEqual(signatureArgs({slotStart:451500016,roundTrip},"out"),
        ["--slot-start","451500016","--out","out","--round-trip","@"+resolve(roundTrip.path)]);
    for(const input of [{slotStart:1,roundTrip,replace},{slotStart:1,roundTrip,batch:[replace]},
        {slotStart:1,roundTrip,overrides:[]},{tx:"1".repeat(64),roundTrip}])
        assert.throws(()=>signatureArgs(input,"out"),e=>e.code==="INVALID_REQUEST");
});

test("round-trip completion preserves a failed sell and rejects selling a different amount",()=>{
    const replayBoundary={kind:"slot-start",slot:451500016,parentSlot:451500014,transactionIndex:0};
    const originalControl={status:"NOT_APPLICABLE"};
    const receipt={scope:"slot-start-orca-round-trip/v1",replayBoundary,prefixTransactionsExecuted:0,originalControl,
        verification:originalControl,bankInitialization:{verification:{status:"INITIALIZED"}}};
    const roundTrip={schema:"svm-orca-classic-round-trip/v1",status:"SELL_FAILED",creditedAtoms:"9007199254740999",
        sellRequestedAtoms:"9007199254740999"};
    const result={replayBoundary,prefixTransactionsExecuted:0,original:null,originalControl,
        whatIf:{transactions:[{status:"ok"},{status:"error"}]},roundTrip};
    verifySlotStartCompletion(receipt,result,replayBoundary.slot,"round-trip");
    const wrong={...result,roundTrip:{...roundTrip,sellRequestedAtoms:"9007199254741000"}};
    assert.throws(()=>verifySlotStartCompletion(receipt,wrong,replayBoundary.slot,"round-trip"),e=>e.code==="RECEIPT_INTEGRITY");
});
