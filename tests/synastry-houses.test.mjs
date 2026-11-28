import test from 'node:test';
import assert from 'node:assert/strict';
import {commonHouseSystems,synastryHouseRows} from '../src/app/astro/synastry-houses.ts';
const cusps=start=>Array.from({length:12},(_,i)=>(start+i*30)%360);
const chart=(sun,moon,start)=>({planets:{Sun:{longitude:sun},Moon:{longitude:moon},Mars:{longitude:20}},houses:{egizia:{house:cusps(start)}}});
const visible={Sun:{shown:true},Moon:{shown:true},Mars:{shown:false}};
test('house systems are intersected in natal order without assuming a fallback',()=>{
  assert.deepEqual(commonHouseSystems(['placido','egizia','koch'],['koch','egizia']),['egizia','koch']);
  assert.deepEqual(commonHouseSystems(['placido'],['koch']),[]);
});
test('source positions use target cusps, wrap at zero and reverse direction',()=>{
  const natal=chart(10,220,0),other=chart(90,30,15);
  assert.deepEqual(synastryHouseRows(natal,other,'egizia',visible),[{name:'Sun',house:12},{name:'Moon',house:7}]);
  assert.deepEqual(synastryHouseRows(other,natal,'egizia',visible),[{name:'Sun',house:4},{name:'Moon',house:2}]);
  other.planets.Sun.longitude=30;
  assert.equal(synastryHouseRows(other,natal,'egizia',visible)[0].house,2);
});
test('missing and malformed cusps never invent a house',()=>{
  const natal=chart(10,220,0),other=chart(90,30,15);
  assert.deepEqual(synastryHouseRows(natal,other,'placido',visible),[]);
  other.houses.egizia.house=Array(12).fill(0);
  assert.deepEqual(synastryHouseRows(natal,other,'egizia',visible),[{name:'Sun',house:null},{name:'Moon',house:null}]);
});
