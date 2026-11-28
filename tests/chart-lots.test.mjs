import test from 'node:test';
import assert from 'node:assert/strict';
import {chartLots} from '../src/app/astro/chart-lots.ts';

// Fictional chart; the shared compatibility profile supplies every formula.
const data={planets:Object.fromEntries(Object.entries({Sun:0,Moon:60,Mercury:30,Venus:40,Mars:50,Jupiter:70,Saturn:80})
  .map(([name,longitude])=>[name,{longitude}])),
  houses:{placido:{ascendant:90,mc:0,house:Array.from({length:12},(_,i)=>(90+i*30)%360)}}};

test('kleroi and Regolo positions preserve zeros, house placement and explicit legacy sect',()=>{
  const x=chartLots(data,'placido',true);
  assert.equal(x.sect,'DAY');
  assert.equal(x.kleroi.length,9);
  assert.equal(x.kleroi.find(p=>p.name==='Daimon').longitude,30);
  assert.equal(x.kleroi.find(p=>p.name==='Tyche').longitude,150);
  assert.equal(x.parts.essentials.find(p=>p.name==='Padre').longitude,10);
  assert.equal(x.parts.houses.length,12);
  assert.equal(x.parts.houses[3].some(p=>p.name==='esito'),false);
  assert.equal(x.parts.houses[7].some(p=>p.name==='tempo della morte'),false);
});
test('missing chart, known time, house or luminary never invents lots',()=>{
  assert.equal(chartLots(null,'placido',true),null);
  assert.equal(chartLots(data,'placido',false),null);
  assert.equal(chartLots(data,'missing',true),null);
  assert.equal(chartLots({...data,planets:{Sun:{longitude:0}}},'placido',true),null);
});
test('missing an optional planetary input keeps available kleroi but does not invent Regolo parts',()=>{
  const x=chartLots({...data,planets:{Sun:{longitude:0},Moon:{longitude:60}}},'placido',true);
  assert.deepEqual(x.kleroi.map(row=>row.name),['Daimon','Tyche','Ananke','Basis']);
  assert.equal(x.parts,null);
});
test('night sect reaches the night Regolo rule without changing the chart facts',()=>{
  const night={...data,planets:{...data.planets,Sun:{longitude:120}}};
  const x=chartLots(night,'placido',true);
  assert.equal(x.sect,'NIGHT');
  assert.equal(x.kleroi.find(p=>p.name==='Daimon').longitude,30);
  assert.equal(x.parts.houses[9].find(p=>p.name==='compravendita').longitude,330);
});
test('new-moon-dependent formulas appear only when the longitude is supplied',()=>{
  const x=chartLots(data,'placido',true,285);
  assert.equal(x.parts.houses[3].some(p=>p.name==='esito'),true);
  assert.equal(x.parts.houses[7].some(p=>p.name==='tempo della morte'),true);
  assert.equal(chartLots(data,'placido',true).parts.houses[3].some(p=>p.name==='esito'),false);
});
