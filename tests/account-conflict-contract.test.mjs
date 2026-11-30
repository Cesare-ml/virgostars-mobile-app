import test from 'node:test';
import assert from 'node:assert/strict';
import {requestConflictView,requestAcceptRemote,requestMergeConflict,requestKeepMissing} from '../src/app/native/account-conflict-contract.ts';
import {validChartRecord} from '../src/app/native/chart-archive-contract.ts';

const id='11111111-1111-4111-8111-111111111111',remoteId='22222222-2222-4222-8222-222222222222',token='a'.repeat(64);
const draft={id,name:'Bozza',utcIso:'2001-02-03T04:05:06.000Z',timeZone:'UTC',latMicro:0,lngMicro:0,placeName:''};
const remote={id:remoteId,name:'Online',localDate:'2001-02-03',localTime:'04:05:06',timeZone:'UTC',placeMode:'manual',placeName:'',latitude:0,longitude:0,revision:2};
const view={chartId:id,draft,remote,reviewToken:token};
const transport=value=>({isNative:()=>true,invoke:async()=>value});

test('keeping a missing chart validates ids and treats a lost reply as unconfirmed',async()=>{
  assert.equal(await requestKeepMissing(transport({version:1,status:'kept'}),id,remoteId),'kept');
  assert.equal(await requestKeepMissing(transport({version:1,status:'kept',extra:true}),id,remoteId),'sync_unconfirmed');
  assert.equal(await requestKeepMissing({isNative:()=>true,invoke:async()=>{throw Error('lost')}},id,remoteId),'sync_unconfirmed');
  assert.equal(await requestKeepMissing(transport({}),'invalid',remoteId),'invalid_request');
});

test('conflict review requires matching chart, bounded remote fields and exact review token',async()=>{
  assert.equal((await requestConflictView(transport({version:1,status:'ok',view}),id,validChartRecord)).kind,'ready');
  for(const bad of [{...view,chartId:remoteId},{...view,reviewToken:'x'},
    {...view,draft:{...draft,id:remoteId}},{...view,remote:{...remote,latitude:999999999}},{...view,extra:'x'}]) {
    assert.equal((await requestConflictView(transport({version:1,status:'ok',view:bad}),id,validChartRecord)).kind,'unavailable');
  }
  assert.equal((await requestConflictView(transport({version:1,status:'ok',view:{...view,remote:null}}),id,validChartRecord)).kind,'ready');
});
test('remote choice treats lost or malformed reply as unconfirmed',async()=>{
  assert.equal(await requestAcceptRemote(transport({version:1,status:'accepted'}),id,token),'accepted');
  assert.equal(await requestAcceptRemote(transport({version:1,status:'accepted',extra:true}),id,token),'sync_unconfirmed');
  assert.equal(await requestAcceptRemote({isNative:()=>true,invoke:async()=>{throw Error('lost')}},id,token),'sync_unconfirmed');
  assert.equal(await requestAcceptRemote(transport({}),id,'invalid'),'invalid_request');
});
test('a selected merge is queued with a strict response and never reports a lost reply as success',async()=>{
  const request={chartId:id,reviewToken:token,chart:draft,payload:{mutationId:remoteId,name:draft.name,localDate:'2001-02-03',localTime:'04:05:06',
    timeUnknown:false,utcIso:draft.utcIso,timeZone:'UTC',latMicro:0,lngMicro:0,placeName:'',groups:[]}};
  assert.equal(await requestMergeConflict(transport({version:1,status:'queued'}),request),'queued');
  assert.equal(await requestMergeConflict(transport({version:1,status:'accepted'}),request),'sync_unconfirmed');
  assert.equal(await requestMergeConflict({isNative:()=>true,invoke:async()=>{throw Error('lost')}},request),'sync_unconfirmed');
  assert.equal(await requestMergeConflict(transport({}),{...request,chartId:remoteId}),'invalid_request');
});
