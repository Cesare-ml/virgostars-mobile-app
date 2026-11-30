import test from 'node:test';
import assert from 'node:assert/strict';
import {planAccountChart,prepareAccountChart} from '../src/app/astro/account-chart.ts';
import {civilTimeToUtc} from '../src/app/astro/civil-time.ts';

const chart={id:'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa',name:'Synthetic',localDate:'2000-01-01',
  localTime:'12:34:56',timeZone:'Europe/Rome',placeName:'Synthetic',latitudeMicrodegrees:41893000,longitudeMicrodegrees:12483000};
test('account chart conversion requires known time, zone and both coordinates',()=>{
  assert.deepEqual(planAccountChart(chart,civilTimeToUtc),{kind:'ready',utcIso:'2000-01-01T11:34:56.000Z',timeZone:'Europe/Rome',latMicro:41893000,lngMicro:12483000});
  for(const field of ['localTime','timeZone','latitudeMicrodegrees','longitudeMicrodegrees']) assert.equal(planAccountChart({...chart,[field]:null},civilTimeToUtc).kind,'missing');
  assert.equal(planAccountChart({...chart,timeZone:'unknown/zone'},civilTimeToUtc).kind,'unknown_zone');
  assert.equal(planAccountChart({...chart,localDate:'1500-01-01'},civilTimeToUtc).kind,'invalid');
  assert.equal(planAccountChart({...chart,latitudeMicrodegrees:90000001},civilTimeToUtc).kind,'invalid');
});
test('DST overlap needs an explicit occurrence and gaps are never guessed',()=>{
  const repeated={...chart,localDate:'2026-10-25',localTime:'02:30:00'};
  assert.equal(planAccountChart(repeated,civilTimeToUtc).kind,'ambiguous');
  assert.equal(planAccountChart(repeated,civilTimeToUtc,'earlier').utcIso,'2026-10-25T00:30:00.000Z');
  assert.equal(planAccountChart(repeated,civilTimeToUtc,'later').utcIso,'2026-10-25T01:30:00.000Z');
  assert.equal(planAccountChart({...chart,localDate:'2026-03-29',localTime:'02:30:00'},civilTimeToUtc).kind,'nonexistent');
});
test('opening revalidates the chart and refuses a changed server record',async()=>{
  let calculations=0;
  const services={sync:async()=>({kind:'ready',status:'synced',charts:[{...chart,name:'Changed'}]}),current:()=>true,resolve:civilTimeToUtc,
    calculate:async()=>{calculations++;return {kind:'ready',chart:{}};}};
  const result=await prepareAccountChart(chart,'',services);
  assert.equal(result.kind,'changed');assert.equal(result.charts[0].name,'Changed');assert.equal(calculations,0);
});
test('a fresh valid chart is calculated with its own date and coordinates',async()=>{
  let request;
  const result=await prepareAccountChart(chart,'',{sync:async()=>({kind:'ready',status:'synced',charts:[{...chart}]}),
    current:()=>true,resolve:civilTimeToUtc,calculate:async value=>{request=value;return {kind:'ready',chart:{synthetic:true}};}});
  assert.equal(result.kind,'ready');
  assert.deepEqual(request,{utcIso:'2000-01-01T11:34:56.000Z',latMicro:41893000,lngMicro:12483000});
  assert.equal(result.chart.id,chart.id);
});
test('revoked sessions and ambiguous times never calculate implicitly',async()=>{
  let calculations=0;
  const calculate=async()=>{calculations++;return {kind:'ready',chart:{}};};
  const base={current:()=>true,resolve:civilTimeToUtc,calculate};
  const rejected=await prepareAccountChart(chart,'',{...base,sync:async()=>({kind:'failure',reason:'authorization'})});
  assert.deepEqual(rejected,{kind:'failure',reason:'authorization'});
  const ambiguous={...chart,localDate:'2026-10-25',localTime:'02:30:00'};
  const result=await prepareAccountChart(ambiguous,'',{...base,sync:async()=>({kind:'ready',status:'synced',charts:[ambiguous]})});
  assert.equal(result.kind,'ambiguous');assert.equal(calculations,0);
});
test('logout or backgrounding cancels before and during an account chart calculation',async()=>{
  let current=true,calculations=0,finishSync;
  const pendingSync=new Promise(resolve=>{finishSync=resolve;});
  const services={sync:()=>pendingSync,current:()=>current,resolve:civilTimeToUtc,
    calculate:async()=>{calculations++;return {kind:'ready',chart:{}};}};
  const first=prepareAccountChart(chart,'',services);
  current=false;finishSync({kind:'ready',status:'synced',charts:[chart]});
  assert.equal((await first).kind,'cancelled');assert.equal(calculations,0);
  current=true;let finishCalculation,started;
  const onStart=new Promise(resolve=>{started=resolve;});
  const pendingCalculation=new Promise(resolve=>{finishCalculation=resolve;});
  const second=prepareAccountChart(chart,'',{...services,sync:async()=>({kind:'ready',status:'synced',charts:[chart]}),
    calculate:()=>{started();return pendingCalculation;}});
  await onStart;current=false;finishCalculation({kind:'ready',chart:{}});
  assert.equal((await second).kind,'cancelled');
});
