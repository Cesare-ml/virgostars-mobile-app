import test from 'node:test';
import assert from 'node:assert/strict';
import {planAccountChartCreate} from '../src/app/astro/account-chart-create.ts';
import {civilTimeToUtc,instantToCivilExact} from '../src/app/astro/civil-time.ts';
import {validChartRecord} from '../src/app/native/chart-archive-contract.ts';

const chart={id:'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa',name:'Synthetic',utcIso:'2000-01-01T11:34:56.000Z',
  timeZone:'Europe/Rome',latMicro:0,lngMicro:12483000,placeName:'Synthetic'};
const mutation='bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb';
const deps={validChartRecord,instantToCivilExact,civilTimeToUtc};
const plan=(value=chart,id=mutation)=>planAccountChartCreate(value,id,deps);

test('prepares an exact, deterministic create payload without adding groups',()=>{
  const expected={mutationId:mutation,name:'Synthetic',localDate:'2000-01-01',localTime:'12:34:56',timeUnknown:false,
    utcIso:'2000-01-01T11:34:56.000Z',timeZone:'Europe/Rome',latMicro:0,lngMicro:12483000,placeName:'Synthetic',groups:[]};
  const result=plan();
  assert.deepEqual(result,{kind:'ready',payload:expected});
  assert.deepEqual(plan(),result);
  assert.ok(Object.isFrozen(result.payload) && Object.isFrozen(result.payload.groups));
  assert.equal(plan({...chart,utcIso:'2000-01-01T11:34:00Z'}).payload.localTime,'12:34:00');
});

test('rejects invalid data and values the server cannot store without loss',()=>{
  assert.equal(plan(chart,'not-a-uuid').kind,'invalid');
  assert.equal(plan({...chart,name:''}).kind,'invalid');
  assert.equal(plan({...chart,latMicro:90000001}).kind,'invalid');
  assert.equal(plan({...chart,utcIso:'2000-01-01T11:34:56.001Z'}).kind,'subsecond');
  assert.equal(plan({...chart,placeName:'x'.repeat(101)}).kind,'place_too_long');
  assert.equal(plan({...chart,timeZone:'Unknown/Zone'}).kind,'unknown_zone');
  assert.equal(plan({...chart,utcIso:'2026-10-25T00:30:00.000Z'}).kind,'ambiguous');
  assert.equal(plan({...chart,utcIso:'2026-10-25T01:30:00.000Z'}).kind,'ambiguous');
});

test('fails closed when the bundled time zone result disagrees with the runtime',()=>{
  const mismatch={...deps,instantToCivilExact:()=>({civil:'2000-01-01T13:34:56',occurrence:''}),
    civilTimeToUtc:()=>({kind:'ready',utcIso:chart.utcIso})};
  assert.equal(planAccountChartCreate(chart,mutation,mismatch).kind,'zone_mismatch');
});
