import {test} from "node:test";
import assert from "node:assert/strict";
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
