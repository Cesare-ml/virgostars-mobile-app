import test from 'node:test';
import assert from 'node:assert/strict';
import {requestFixedStars} from '../src/app/native/fixed-stars-contract.ts';
const request={utcIso:'2000-01-01T12:00:00.000Z',latMicro:0,lngMicro:0};
const star={id:1,name:'Example',longitudeDeg:120,latitudeDeg:0,magnitude:null,approximate:true,constellation:null,trueAltitudeDeg:10,azimuthSouthWestDeg:30};
const response={protocolVersion:1,status:'ok',catalog:'catalog',unavailableCount:0,stars:[star]};
const port=value=>({isNative:()=>true,invoke:async(command,args)=>{assert.equal(command,'calculate_fixed_stars');assert.deepEqual(args.request,{protocolVersion:1,...request});return value;}});
test('returns bounded native star positions and explicit catalogue metadata',async()=>{
  assert.deepEqual(await requestFixedStars(port(response),request),{kind:'ready',catalog:'catalog',unavailableCount:0,stars:[star]});
  assert.equal((await requestFixedStars(port({...response,status:'catalog_invalid',stars:[]}),request)).kind,'catalog_invalid');
  assert.equal((await requestFixedStars(port({...response,status:'catalog_missing',stars:[]}),request)).kind,'catalog_missing');
});
test('rejects duplicate IDs, invalid angles and malformed native results',async()=>{
  for(const reply of [null,{...response,stars:[star,star]},{...response,stars:[{...star,longitudeDeg:360}]},
    {...response,stars:[{...star,name:'bad\nname'}]},{...response,stars:[{...star,trueAltitudeDeg:null}]},
    {...response,stars:[{...star,azimuthSouthWestDeg:360}]},{...response,unavailableCount:2048}])
    assert.equal((await requestFixedStars(port(reply),request)).kind,'unavailable');
});
test('older native results without horizon coordinates remain usable without invented values',async()=>{
  const {trueAltitudeDeg,azimuthSouthWestDeg,...oldStar}=star;
  const result=await requestFixedStars(port({...response,stars:[oldStar]}),request);
  assert.equal(result.kind,'ready');
  assert.equal(result.stars[0].trueAltitudeDeg,null);
  assert.equal(result.stars[0].azimuthSouthWestDeg,null);
});
test('preserves bounded Desktop interpretations and rejects malformed entries',async()=>{
  const interpretations={Sun:'Fictional interpretation.\nSecond line.',MC:'Fictional axis.'};
  const good=await requestFixedStars(port({...response,stars:[{...star,interpretations}]}),request);
  assert.equal(good.kind,'ready');assert.deepEqual(good.stars[0].interpretations,interpretations);
  for(const bad of [{Sun:'x'.repeat(8193)},{Sun:5},{'': 'text'},Object.fromEntries(Array.from({length:33},(_,i)=>['k'+i,'v']))])
    assert.equal((await requestFixedStars(port({...response,stars:[{...star,interpretations:bad}]}),request)).kind,'unavailable');
});
test('invalid and browser requests never call the host',async()=>{
  const browser={isNative:()=>false,invoke:()=>{throw Error('unexpected');}};
  assert.equal((await requestFixedStars(browser,request)).kind,'not_native');
  assert.equal((await requestFixedStars(browser,{...request,latMicro:90_000_001})).kind,'invalid_request');
});
