import test from 'node:test';
import assert from 'node:assert/strict';
import {requestAccountReconcile} from '../src/app/native/account-reconcile-contract.ts';

const id='11111111-1111-4111-8111-111111111111';
const report={attempted:2,completed:1,pending:1,blocked:0,conflicts:[{chartId:id,kind:'update'}],moreConflicts:false,interrupted:true};
const transport=value=>({isNative:()=>true,invoke:async()=>value});

test('bounded account reconciliation reports are accepted and isolated from malformed IPC',async()=>{
  const result=await requestAccountReconcile(transport({version:1,status:'ok',report}));
  assert.equal(result.kind,'ready');assert.deepEqual(result.report,report);
  for(const bad of [{...report,completed:3},{...report,attempted:4},{...report,conflicts:[{chartId:id,kind:'delete'},{chartId:id,kind:'update'}]},
    {...report,conflicts:[{chartId:id,kind:'unknown'}]},{...report,extra:true}]) {
    assert.equal((await requestAccountReconcile(transport({version:1,status:'ok',report:bad}))).kind,'unavailable');
  }
  assert.equal((await requestAccountReconcile(transport({version:1,status:'authorization',report:null}))).kind,'authorization');
  assert.equal((await requestAccountReconcile({isNative:()=>true,invoke:async()=>{throw Error('lost')} })).kind,'unavailable');
});
