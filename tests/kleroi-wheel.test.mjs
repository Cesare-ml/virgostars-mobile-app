import test from 'node:test';
import assert from 'node:assert/strict';
import {applyWheelKleroi,filterWheelKleroi} from '../src/app/astro/kleroi-wheel.ts';

const row=(name,longitude)=>({name,longitude,signIndex:0,degreeInSign:0,house:null});
const rows=[row('Tyche',12),row('Daimon',200),row('Eros',22),row('Nike',350)];

test('wheel selection follows the Studio groups and omits missing or invalid lots',()=>{
  assert.deepEqual(filterWheelKleroi(rows,'principal').map(x=>x.name),['Tyche','Daimon']);
  assert.deepEqual(filterWheelKleroi(rows,'planetary').map(x=>x.name),['Eros','Nike']);
  assert.deepEqual(filterWheelKleroi([...rows,row('Tyche',NaN),row('Other',5),row('Basis',360)],'all'),rows);
  assert.deepEqual(filterWheelKleroi(rows,'unexpected'),[]);
});

test('renderer receives only present computed positions and enables their aspect endpoints',()=>{
  const chart={planets:{Sun:{longitude:42}}};
  const points={Tyche:{aspVerso:false},Daimon:{aspVerso:false},Eros:{aspVerso:false},Nike:{aspVerso:false}};
  const options={settaggi:{elementi_celesti:points}};
  applyWheelKleroi(chart,options,filterWheelKleroi(rows,'planetary'));
  assert.equal(options.kleros,'visualizza sorti');
  assert.deepEqual(chart.planets,{Sun:{longitude:42},Eros:{longitude:22},Nike:{longitude:350}});
  assert.equal(points.Eros.aspVerso,true);
  assert.equal(points.Tyche.aspVerso,false);
  const noLots={planets:{}};
  const off={settaggi:{elementi_celesti:{}}};
  applyWheelKleroi(noLots,off,[row('Missing',4)]);
  assert.deepEqual(noLots.planets,{});
  assert.equal(off.kleros,undefined);
});
