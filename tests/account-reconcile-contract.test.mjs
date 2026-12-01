import test from 'node:test';
import assert from 'node:assert/strict';
import {requestAccountReconcile,updateConflictList} from '../src/app/native/account-reconcile-contract.ts';

const id='11111111-1111-4111-8111-111111111111';
const report={attempted:2,completed:1,completedIds:['22222222-2222-4222-8222-222222222222'],pending:1,blocked:0,conflicts:[{chartId:id,kind:'update'}],createIssue:null,moreConflicts:false,interrupted:true};
const transport=value=>({isNative:()=>true,invoke:async()=>value});

test('bounded account reconciliation reports are accepted and isolated from malformed IPC',async()=>{
  const result=await requestAccountReconcile(transport({version:1,status:'ok',report}));
  assert.equal(result.kind,'ready');assert.deepEqual(result.report,report);
  for(const bad of [{...report,completed:3},{...report,attempted:4},{...report,conflicts:[{chartId:id,kind:'delete'},{chartId:id,kind:'update'}]},
    {...report,conflicts:[{chartId:id,kind:'unknown'}]},{...report,completedIds:[]},
    {...report,createIssue:{chartId:id,reason:'unknown'}},{...report,createIssue:{chartId:id,reason:'create_archive_full'},interrupted:false},
    {...report,createIssue:{chartId:id,reason:'create_archive_full'},pending:0},
    {...report,createIssue:{chartId:report.completedIds[0],reason:'create_archive_full'}},{...report,extra:true}]) {
    assert.equal((await requestAccountReconcile(transport({version:1,status:'ok',report:bad}))).kind,'unavailable');
  }
  assert.equal((await requestAccountReconcile(transport({version:1,status:'authorization',report:null}))).kind,'authorization');
  assert.equal((await requestAccountReconcile({isNative:()=>true,invoke:async()=>{throw Error('lost')} })).kind,'unavailable');
});
test('a bounded create rejection identifies the affected chart without declaring it failed permanently',async()=>{
  const createIssue={chartId:id,reason:'create_archive_full'};
  const result=await requestAccountReconcile(transport({version:1,status:'ok',report:{...report,createIssue}}));
  assert.equal(result.kind,'ready');assert.deepEqual(result.report.createIssue,createIssue);
});

test('resolving one conflict preserves all the other charts and conflict kinds',()=>{
  const second='22222222-2222-4222-8222-222222222222',third='33333333-3333-4333-8333-333333333333';
  const conflicts=[{chartId:id,kind:'update'},{chartId:second,kind:'update'},{chartId:third,kind:'delete'}];
  assert.deepEqual(updateConflictList(conflicts,id,'update',false),conflicts.slice(1));
  assert.deepEqual(updateConflictList(conflicts,third,'update',false),conflicts);
  assert.deepEqual(updateConflictList(conflicts,id,'delete',true),[conflicts[1],conflicts[2],{chartId:id,kind:'delete'}]);
  assert.deepEqual(conflicts,[{chartId:id,kind:'update'},{chartId:second,kind:'update'},{chartId:third,kind:'delete'}]);
});

test('multiple independent conflicts survive the native reconciliation response',async()=>{
  const second='22222222-2222-4222-8222-222222222222',third='33333333-3333-4333-8333-333333333333';
  const conflicts=[{chartId:id,kind:'update'},{chartId:second,kind:'update'},{chartId:third,kind:'delete'}];
  const result=await requestAccountReconcile(transport({version:1,status:'ok',report:{...report,conflicts}}));
  assert.equal(result.kind,'ready');assert.deepEqual(result.report.conflicts,conflicts);
});
