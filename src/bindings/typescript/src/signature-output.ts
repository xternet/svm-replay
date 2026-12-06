import {isDeepStrictEqual} from "node:util";
import {confined,readArtifact} from "./io.js";
import {decodeJson} from "./request.js";
import {ReplayError,type Artifact,type ArtifactHandle,type JsonObject,type Receipt} from "./types.js";

/** Returned JSON must match the verified bytes, not merely a matching receipt header. */
export async function verifySignatureOutput(full:JsonObject,receipt:Receipt,root:string,fields:readonly string[],max:number):Promise<ArtifactHandle|undefined>{
    const fail=(message:string):never=>{throw new ReplayError("RECEIPT_INTEGRITY",message);};
    if(receipt.outcome!=="COMPLETED"){
        if(receipt.output!==undefined||full.result!==undefined)fail("non-completed outcome has result");
        return undefined;
    }
    if(receipt.output===undefined)fail("completed result missing");
    const output=receipt.output as Artifact;
    const bytes=await readArtifact(root,output,max);
    const expected=decodeJson(bytes.toString("utf8")) as JsonObject;
    if(fields.length>0)selectFields(expected,fields);
    if(!isDeepStrictEqual(full.result,expected))fail("returned result differs from verified artifact");
    const trace=full.trace;
    if(trace!==undefined){
        if(trace===null||typeof trace!=="object"||Array.isArray(trace)||!Array.isArray(trace.exports))fail("invalid trace exports");
        const exports=(trace as JsonObject).exports as JsonObject[];
        const wanted=fields.length===0||fields.includes("trace");
        for(const entry of exports){
            if(!wanted){if(entry.data!==undefined)fail("unselected trace payload returned");continue;}
            if(typeof entry.file!=="string"||typeof entry.sha256!=="string")fail("trace pin missing");
            const payload=await readArtifact(root,{file:entry.file as string,sha256:entry.sha256 as string},256*1024*1024);
            if(!isDeepStrictEqual(entry.data,decodeJson(payload.toString("utf8"))))fail("returned trace differs from verified artifact");
        }
    }
    return {...output,path:await confined(root,output.file),bytes:bytes.length};
}

/** A verified artifact can describe a synthetic result, but never a verified historical fill. */
export function verifySlotStartCompletion(receipt:Receipt,result:JsonObject,slot:number,mode:"single"|"batch"|"round-trip"="single"):void{
    const boundary=receipt.replayBoundary as JsonObject|undefined;
    const control=receipt.originalControl as JsonObject|undefined;
    const bank=receipt.bankInitialization as {verification?:{status?:string}}|undefined;
    const parent=boundary?.parentSlot;
    const scope={single:"slot-start-synthetic-payload/v1",batch:"slot-start-independent-batch/v1",
        "round-trip":"slot-start-orca-round-trip/v1"}[mode];
    if(receipt.scope!==scope||boundary?.kind!=="slot-start"||boundary.slot!==slot||
        boundary.transactionIndex!==0||typeof parent!=="number"||!Number.isSafeInteger(parent)||parent<0||parent>=slot||
        receipt.prefixTransactionsExecuted!==0||control?.status!=="NOT_APPLICABLE"||receipt.verification?.status!=="NOT_APPLICABLE"||
        bank?.verification?.status!=="INITIALIZED"||result.original!==null||result.prefixTransactionsExecuted!==0||
        !isDeepStrictEqual(result.replayBoundary,boundary)||!isDeepStrictEqual(result.originalControl,control))
        throw new ReplayError("RECEIPT_INTEGRITY","slot-start completion differs from the requested initialized boundary");
    if(mode==="batch"){
        const {variants,initialStateSha256}=result;
        if(typeof initialStateSha256!=="string"||!/^[0-9a-f]{64}$/.test(initialStateSha256)||
            !Array.isArray(variants)||variants.length<1||variants.length>16||variants.some((value,index)=>{
                const variant=value as JsonObject|null;
                const pins=variant?.pins as JsonObject|undefined;
                const whatIf=variant?.whatIf as JsonObject|undefined;
                return variant?.variantIndex!==index||pins?.initialStateSha256!==initialStateSha256||
                    !Array.isArray(whatIf?.transactions)||whatIf.transactions.length!==1;
            })) throw new ReplayError("RECEIPT_INTEGRITY","batch alternatives do not share the same initialized state");
    }
    if(mode==="round-trip")verifyRoundTrip(result);

}

function verifyRoundTrip(result:JsonObject):void{
    const measured=result.roundTrip as JsonObject|undefined;
    const whatIf=result.whatIf as JsonObject|undefined;
    const status=measured?.status;
    const boughtOnly=status==="BUY_FAILED"||status==="NO_BUY_CREDIT";
    const atLeastAttemptedSell=status==="COMPLETED"||status==="SELL_FAILED"||status==="SELL_AMOUNT_MISMATCH"||status==="NO_SELL_CREDIT";
    const positiveAtoms=(value:unknown)=>typeof value==="string"&&/^[1-9][0-9]{0,19}$/.test(value);
    if(measured?.schema!=="svm-orca-classic-round-trip/v1"||(!boughtOnly&&!atLeastAttemptedSell)||
        !Array.isArray(whatIf?.transactions)||whatIf.transactions.length!==(boughtOnly?1:2)||
        (atLeastAttemptedSell&&(!positiveAtoms(measured.creditedAtoms)||measured.sellRequestedAtoms!==measured.creditedAtoms))||
        (status==="COMPLETED"&&(measured.soldAtoms!==measured.creditedAtoms||!positiveAtoms(measured.sellCreditedAtoms))))
        throw new ReplayError("RECEIPT_INTEGRITY","round-trip outcome differs from the credited and executed amounts");
}

function selectFields(expected:JsonObject,fields:readonly string[]):void{
        for(const name of ["original","replacement","accountOverride","requestedOverrides"]){
            const tx=expected[name];
            if(tx!==null&&typeof tx==="object"&&!Array.isArray(tx))for(const key of Object.keys(tx))if(!fields.includes(key))delete tx[key];
        }
        const whatIf=expected.whatIf;
        if(whatIf!==null&&typeof whatIf==="object"&&!Array.isArray(whatIf)&&Array.isArray(whatIf.transactions)){
            for(const tx of whatIf.transactions)if(tx!==null&&typeof tx==="object"&&!Array.isArray(tx))
                for(const key of Object.keys(tx))if(!fields.includes(key))delete tx[key];
        }
    if(Array.isArray(expected.variants))for(const variant of expected.variants)
        if(variant!==null&&typeof variant==="object"&&!Array.isArray(variant))selectFields(variant,fields);
}
