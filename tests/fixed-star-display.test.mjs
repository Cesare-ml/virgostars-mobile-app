import test from 'node:test';
import assert from 'node:assert/strict';
import {fixedStarDisplay,starWithinMagnitude} from '../src/app/astro/fixed-star-display.ts';
import {formatDegreeInSign} from '../src/app/astro/chart-inspector.ts';

const star={id:1,name:'Example',longitudeDeg:359.999999999,latitudeDeg:2,magnitude:null,approximate:true,
  constellation:null,trueAltitudeDeg:-5,azimuthSouthWestDeg:270};
const cusps=start=>Array.from({length:12},(_,i)=>(start+i*30)%360);

test('sign, truncation, selected natal cusps and north-east azimuth use shared conventions',()=>{
  const result=fixedStarDisplay(star,cusps(0));
  assert.equal(result.signIndex,11);assert.equal(formatDegreeInSign(result.degreeInSign),"29°59'");assert.equal(result.house,12);
  assert.equal(result.azimuthNorthEastDeg,90);assert.equal(result.star.trueAltitudeDeg,-5);
  assert.equal(fixedStarDisplay({...star,longitudeDeg:0},cusps(15)).house,12);
  assert.equal(fixedStarDisplay({...star,longitudeDeg:15},cusps(15)).house,1);
});
test('missing house or horizon does not invent data',()=>{
  assert.equal(fixedStarDisplay(star,undefined).house,null);
  assert.equal(fixedStarDisplay(star,Array(12).fill(0)).house,null);
  assert.equal(fixedStarDisplay({...star,azimuthSouthWestDeg:null,trueAltitudeDeg:null},cusps(0)).azimuthNorthEastDeg,null);
});
test('maximum magnitude includes its boundary and treats unknown separately',()=>{
  assert.equal(starWithinMagnitude({magnitude:-1},2,false),true);
  assert.equal(starWithinMagnitude({magnitude:2},2,false),true);
  assert.equal(starWithinMagnitude({magnitude:2.01},2,true),false);
  assert.equal(starWithinMagnitude({magnitude:null},null,false),false);
  assert.equal(starWithinMagnitude({magnitude:null},2,true),true);
});
