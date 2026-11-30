import test from 'node:test';
import assert from 'node:assert/strict';
import {requestAccountDelete} from '../src/app/native/account-delete-contract.ts';

test('delete forwards the reviewed request and treats lost responses as uncertain',async()=>{
  const request={operation:'delete',chart:{id:'synthetic'},baseline:{mutationId:'synthetic'}};
  const calls=[];const transport={isNative:()=>true,invoke:async(name,args)=>{calls.push([name,args]);return {version:1,status:'deleted'};}};
  assert.equal(await requestAccountDelete(transport,request),'deleted');assert.deepEqual(calls,[['account_delete',{request}]]);
  assert.equal(await requestAccountDelete({...transport,invoke:async()=>{throw Error('private');}},request),'sync_unconfirmed');
  assert.equal(await requestAccountDelete({...transport,invoke:async()=>({version:1,status:'deleted',extra:true})},request),'sync_unconfirmed');
});
test('capability probe accepts only a valid availability response',async()=>{
  const transport=status=>({isNative:()=>true,invoke:async()=>({version:1,status})});
  assert.equal(await requestAccountDelete(transport('available'),{operation:'probe'}),'available');
  assert.equal(await requestAccountDelete(transport('deleted'),{operation:'probe'}),'not_available');
});
