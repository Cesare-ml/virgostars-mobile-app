import test from 'node:test';
import assert from 'node:assert/strict';
import {requestSynods} from '../src/app/native/synod-events-contract.ts';
import {synodInstants,orderSynods} from '../src/app/astro/synod-selection.ts';
const instant=Date.parse('2026-01-01T00:00:00Z');
const row={body:'Mars',startMillis:instant-10_000,phase:'R2',phaseStatus:'derived_from_recorded_thresholds',phaseStartsMillis:[instant-10_000,instant-9000,instant+1000,instant+2000]};
const port=reply=>({isNative:()=>true,invoke:async (cmd,args)=>{assert.equal(cmd,'synod_events');assert.equal(args.request.utcMillis,instant);return reply;}});
const ok=records=>({protocolVersion:1,status:'ok',records});
test('recorded phases stay ordered and can be selected without inventing dates',async()=>{
  const response=await requestSynods(port(ok([row])),instant);
  assert.equal(response.kind,'ready');
  assert.deepEqual(synodInstants(response.records[0]).map(x=>x.label),['D1','R2','R3','D4']);
  assert.deepEqual(synodInstants({...row,phaseStartsMillis:null}),[{label:'start',millis:row.startMillis}]);
  assert.deepEqual(synodInstants({...row,startMillis:null,phaseStartsMillis:null}),[]);
  assert.equal(orderSynods([{...row,body:'Mars'},{...row,body:'Moon'}])[0].body,'Moon');
});
test('unavailable archives and invalid or fabricated records fail closed',async()=>{
  assert.equal((await requestSynods(port({protocolVersion:1,status:'archive_missing',records:[]}),instant)).kind,'archive_missing');
  for(const rows of [[row,row],[{...row,startMillis:instant+1}],[{...row,phaseStartsMillis:[instant-1,instant-2,instant+1,instant+2]}], [{...row,phase:'bad phase'}]])
    assert.equal((await requestSynods(port(ok(rows)),instant)).kind,'unavailable');
  const never={isNative:()=>false,invoke:()=>{throw Error('unexpected');}};
  assert.equal((await requestSynods(never,instant)).kind,'not_native');
  assert.equal((await requestSynods(never,NaN)).kind,'invalid_request');
});
