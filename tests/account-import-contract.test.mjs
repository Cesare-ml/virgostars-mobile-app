import test from 'node:test';
import assert from 'node:assert/strict';
import {requestAccountImport} from '../src/app/native/account-import-contract.ts';

const a='11111111-1111-4111-8111-111111111111',b='22222222-2222-4222-8222-222222222222',c='33333333-3333-4333-8333-333333333333';
const report={imported:[{chartId:a,remoteId:b}],linked:[],issues:[{remoteId:c,reason:'unsupported'}],more:true,interrupted:false,interruption:null};
const transport=value=>({isNative:()=>true,invoke:async()=>value});
const binding='a'.repeat(64);
const run=transport=>requestAccountImport(transport,binding);

test('import report is bounded and retains independent issues',async()=>{
  assert.deepEqual(await run(transport({version:1,status:'ok',report})),{kind:'ready',report});
  for(const bad of [{...report,imported:[{chartId:a,remoteId:'bad'}]},
    {...report,issues:[{remoteId:b,reason:'changed'}]}, {...report,issues:[{remoteId:c,reason:'unknown'}]}, {...report,linked:[b]},
    {...report,imported:Array(4).fill({chartId:a,remoteId:b})},{...report,interrupted:true},{...report,interruption:'archive_full'},{...report,extra:true}]) {
    assert.equal((await run(transport({version:1,status:'ok',report:bad}))).kind,'unavailable');
  }
});
test('pending creates and lost IPC replies do not claim an import',async()=>{
  assert.equal((await run(transport({version:1,status:'pending_creates',report:null}))).kind,'pending_creates');
  assert.equal((await run({isNative:()=>true,invoke:async()=>{throw Error('lost')} })).kind,'unavailable');
  assert.equal((await run({isNative:()=>false,invoke:async()=>{throw Error('no')} })).kind,'not_available');
});
test('import is bound to the initiating native session',async()=>{
  let invoked=false;
  const native={isNative:()=>true,invoke:async(name,args)=>{invoked=true;assert.equal(name,'account_import_snapshot');assert.deepEqual(args,{binding});return {version:1,status:'authorization',report:null};}};
  assert.equal((await requestAccountImport(native,'bad')).kind,'authorization');
  assert.equal(invoked,false);
  assert.equal((await run(native)).kind,'authorization');
  assert.equal(invoked,true);
});
