import test from 'node:test';
import assert from 'node:assert/strict';
import {requestAccountCreate} from '../src/app/native/account-create-contract.ts';

test('create passes only a typed request and treats a lost reply as unconfirmed',async()=>{
  const request={chart:{id:'synthetic'},payload:{mutationId:'synthetic'}};
  const calls=[];
  const native={isNative:()=>true,invoke:async(name,args)=>{calls.push([name,args]);return {version:1,status:'created'};}};
  assert.equal(await requestAccountCreate(native,request),'created');
  assert.deepEqual(calls,[['account_create',{request}]]);
  assert.equal(await requestAccountCreate({...native,invoke:async()=>{throw Error('private');}},request),'sync_unconfirmed');
  assert.equal(await requestAccountCreate({...native,invoke:async()=>({version:1,status:'created',extra:true})},request),'sync_unconfirmed');
  assert.equal(await requestAccountCreate({...native,invoke:async()=>({version:1,status:'create_archive_full'})},request),'create_archive_full');
});
test('capability probe cannot claim availability from a malformed response',async()=>{
  const native=status=>({isNative:()=>true,invoke:async()=>({version:1,status})});
  assert.equal(await requestAccountCreate(native('available'),null),'available');
  assert.equal(await requestAccountCreate(native('created'),null),'not_available');
  assert.equal(await requestAccountCreate({isNative:()=>false,invoke:async()=>null},null),'not_available');
});
