import test from 'node:test';
import assert from 'node:assert/strict';
import {requestAccountFormDraft} from '../src/app/native/account-form-draft-contract.ts';

const id='11111111-1111-4111-8111-111111111111';
const binding='a'.repeat(64),otherBinding='b'.repeat(64);
const draft={sourceChartId:id,name:'Nome fittizio',utc:'2001-02-',timeZone:'Europe/Rome',occurrence:'',
  latitude:'44.',longitude:'',placeQuery:'Luogo',place:null};
const transport=value=>({isNative:()=>true,invoke:async()=>value});

test('reads partial account form data only from the strict native response',async()=>{
  assert.deepEqual(await requestAccountFormDraft(transport({version:1,status:'ok',state:{revision:1,draft,binding}}),{operation:'read'}),
    {kind:'ready',state:{revision:1,draft,binding}});
  assert.deepEqual(await requestAccountFormDraft(transport({version:1,status:'ok',state:{revision:0,draft:null,binding}}),{operation:'read'}),
    {kind:'ready',state:{revision:0,draft:null,binding}});
  for(const bad of [{revision:0,draft,binding},{revision:1,draft:{...draft,sourceChartId:'wrong'},binding},{revision:1,draft:{...draft,place:{}},binding},
    {revision:1,draft:{...draft,extra:true},binding},{revision:-1,draft:null,binding},{revision:1,draft,binding:'bad'}]) {
    assert.equal((await requestAccountFormDraft(transport({version:1,status:'ok',state:bad}),{operation:'read'})).kind,'unconfirmed');
  }
});
test('commit requires an exact acknowledgement and treats lost replies as uncertain',async()=>{
  const request={operation:'commit',expected:1,draft,binding};
  assert.equal((await requestAccountFormDraft(transport({version:1,status:'ok',state:{revision:2,draft,binding}}),request)).kind,'ready');
  for(const state of [{revision:1,draft,binding},{revision:2,draft:{...draft,name:'changed'},binding},{revision:2,draft:null,binding},{revision:2,draft,binding:otherBinding}]) {
    assert.equal((await requestAccountFormDraft(transport({version:1,status:'ok',state}),request)).kind,'unconfirmed');
  }
  assert.equal((await requestAccountFormDraft({isNative:()=>true,invoke:async()=>{throw Error('lost')}},request)).kind,'unconfirmed');
  assert.equal((await requestAccountFormDraft(transport({version:1,status:'conflict',state:null}),request)).kind,'conflict');
  assert.equal((await requestAccountFormDraft(transport({}),{...request,expected:-1})).kind,'invalid_request');
  assert.equal((await requestAccountFormDraft(transport({}),{...request,draft:{...draft,name:'x'.repeat(81)}})).kind,'invalid_request');
});
test('discard is revisioned and cannot accept a returned older draft',async()=>{
  const request={operation:'commit',expected:2,draft:null,binding};
  assert.equal((await requestAccountFormDraft(transport({version:1,status:'ok',state:{revision:3,draft:null,binding}}),request)).kind,'ready');
  assert.equal((await requestAccountFormDraft(transport({version:1,status:'ok',state:{revision:3,draft,binding}}),request)).kind,'unconfirmed');
});
