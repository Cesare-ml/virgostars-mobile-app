import test from 'node:test';
import assert from 'node:assert/strict';
import {requestAccountInbound} from '../src/app/native/account-inbound-contract.ts';

const a='11111111-1111-4111-8111-111111111111',b='22222222-2222-4222-8222-222222222222';
const good={updated:1,updatedIds:[a],blocked:0,protected:0,verified:[a],unresolved:[{chartId:b,remoteId:a,reason:'missing'}],unresolvedTruncated:false,more:false,interrupted:false};
const invoke=report=>({isNative:()=>true,invoke:async()=>({version:1,status:'ok',report})});

test('only bounded validated incoming reconciliation reports cross IPC',async()=>{
  assert.equal((await requestAccountInbound(invoke(good),null)).kind,'ready');
  for(const bad of [{...good,updated:2},{...good,verified:[a,a]},
    {...good,unresolved:[{chartId:a,remoteId:b,reason:'changed'}]},
    {...good,unresolved:[{chartId:b,remoteId:a,reason:'made_up'}]},{...good,extra:true}]) {
    assert.equal((await requestAccountInbound(invoke(bad),null)).kind,'unavailable');
  }
});
