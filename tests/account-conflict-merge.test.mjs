import test from 'node:test';
import assert from 'node:assert/strict';
import {planConflictMerge} from '../src/app/astro/account-conflict-merge.ts';

const id='11111111-1111-4111-8111-111111111111',mutation='22222222-2222-4222-8222-222222222222';
const view={chartId:id,reviewToken:'a'.repeat(64),draft:{id,name:'Locale',utcIso:'2001-02-03T04:05:06.000Z',timeZone:'UTC',latMicro:0,lngMicro:0,placeName:'A'},
  remote:{id:mutation,name:'Online',localDate:'2001-02-04',localTime:'04:05:06',timeZone:'UTC',placeMode:'manual',placeName:'B',latitude:1000000,longitude:2000000,revision:2}};
const deps={resolve:()=>({kind:'ready',utcIso:'2001-02-04T04:05:06.000Z'}),plan:(chart,mutationId)=>({kind:'ready',payload:{mutationId,name:chart.name,
  localDate:'2001-02-04',localTime:'04:05:06',timeUnknown:false,utcIso:chart.utcIso,timeZone:chart.timeZone,latMicro:chart.latMicro,lngMicro:chart.lngMicro,placeName:chart.placeName,groups:[]}})};

test('merge keeps the explicitly selected name, instant and place as coherent groups',()=>{
  const result=planConflictMerge(view,{name:'local',time:'remote',place:'remote'},mutation,deps);
  assert.equal(result.kind,'ready');assert.deepEqual(result.chart,{id,name:'Locale',utcIso:'2001-02-04T04:05:06.000Z',timeZone:'UTC',latMicro:1000000,lngMicro:2000000,placeName:'B'});
  const opposite=planConflictMerge(view,{name:'remote',time:'local',place:'local'},mutation,deps);
  assert.equal(opposite.chart.name,'Online');assert.equal(opposite.chart.utcIso,view.draft.utcIso);assert.equal(opposite.chart.placeName,'A');
});
test('merge refuses an ambiguous time, unknown place or an invalid write plan',()=>{
  assert.equal(planConflictMerge(view,{name:'local',time:'local',place:'local'},mutation,{...deps,resolve:()=>({kind:'ambiguous'})}).kind,'ambiguous');
  assert.equal(planConflictMerge({...view,remote:{...view.remote,latitude:null}},{name:'local',time:'local',place:'local'},mutation,deps).kind,'missing');
  assert.equal(planConflictMerge(view,{name:'local',time:'local',place:'local'},mutation,{...deps,plan:()=>({kind:'invalid'})}).kind,'invalid');
});
