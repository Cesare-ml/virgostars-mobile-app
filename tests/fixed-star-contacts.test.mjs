import test from 'node:test';
import assert from 'node:assert/strict';
import {fixedStarContact,visibleNatalLongitudes} from '../src/app/astro/fixed-star-contacts.ts';

const star={id:1,name:'Example',longitudeDeg:359.5,latitudeDeg:0,magnitude:null,approximate:false,
  constellation:null,trueAltitudeDeg:0.5,azimuthSouthWestDeg:270};
const house={ascendant:15,ds:195,mc:90,ic:270};

test('Studio contact converts azimuth and wraps the strict longitude orb',()=>{
  assert.deepEqual(fixedStarContact(star,{Sun:0,Moon:0.5},house,1,1),
    {kind:'ready',conjunctions:['Sun'],axis:'AS'});
  assert.equal(fixedStarContact({...star,azimuthSouthWestDeg:90},{},house,1,1).axis,'DS');
  assert.equal(fixedStarContact({...star,trueAltitudeDeg:20,azimuthSouthWestDeg:0},{},house,1,1).axis,'MC');
  assert.equal(fixedStarContact({...star,trueAltitudeDeg:20,azimuthSouthWestDeg:180},{},house,1,1).axis,'IC');
});
test('separate disabled orbs and missing horizons or houses never invent an axis',()=>{
  assert.deepEqual(fixedStarContact(star,{Sun:0},house,1,0),{kind:'ready',conjunctions:['Sun'],axis:null});
  assert.deepEqual(fixedStarContact(star,{Sun:0},null,0,1),{kind:'ready',conjunctions:[],axis:null});
  assert.deepEqual(fixedStarContact({...star,trueAltitudeDeg:null,azimuthSouthWestDeg:null},{Sun:0},house,1,1),{kind:'unavailable'});
});
test('only displayed calculated natal points participate',()=>{
  const data={planets:{Sun:{longitude:1},Moon:{longitude:2},Mars:{longitude:NaN}}};
  assert.deepEqual(visibleNatalLongitudes(data,{Sun:{shown:true},Moon:{shown:false},Mars:{shown:true}}),{Sun:1});
});
