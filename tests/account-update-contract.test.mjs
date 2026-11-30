import test from 'node:test';
import assert from 'node:assert/strict';
import {requestAccountUpdate} from '../src/app/native/account-update-contract.ts';

test('update reports lost or malformed IPC replies as unconfirmed',async()=>{
  const request={operation:'retry',chart_id:'11111111-1111-4111-8111-111111111111'};
  assert.equal(await requestAccountUpdate({isNative:()=>true,invoke:async()=>{throw Error('lost');}},request),'sync_unconfirmed');
  assert.equal(await requestAccountUpdate({isNative:()=>true,invoke:async()=>({version:1,status:'updated',extra:true})},request),'sync_unconfirmed');
  assert.equal(await requestAccountUpdate({isNative:()=>true,invoke:async()=>({version:1,status:'update_conflict'})},request),'update_conflict');
  assert.equal(await requestAccountUpdate({isNative:()=>false,invoke:async()=>null},request),'not_available');
});
