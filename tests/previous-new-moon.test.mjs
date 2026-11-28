import test from 'node:test';
import assert from 'node:assert/strict';
import {requestPreviousNewMoon} from '../src/app/native/previous-new-moon-contract.ts';

const end=2451576;
const reply={protocolVersion:1,status:'ok',julianDayUt:2451550.3,longitudeDeg:285};
const port=result=>({isNative:()=>true,invoke:async(command,args)=>{
  assert.equal(command,'previous_new_moon');assert.deepEqual(args,{request:{protocolVersion:1,julianDayUt:end}});return result;
}});
test('accepts only a bounded earlier new moon and a valid longitude',async()=>{
  assert.deepEqual(await requestPreviousNewMoon(end,port(reply)),{kind:'ready',julianDayUt:2451550.3,longitudeDeg:285});
  for(const bad of [{...reply,julianDayUt:end+1},{...reply,julianDayUt:end-36},
    {...reply,longitudeDeg:360},{...reply,protocolVersion:2},{...reply,status:'busy'}])
    assert.equal((await requestPreviousNewMoon(end,port(bad))).kind,'unavailable');
});
test('preserves explicit unavailable states without invoking invalid or browser requests',async()=>{
  assert.equal((await requestPreviousNewMoon(end,port({protocolVersion:1,status:'busy',julianDayUt:null,longitudeDeg:null}))).kind,'busy');
  const browser={isNative:()=>false,invoke:()=>{throw Error('unexpected');}};
  assert.equal((await requestPreviousNewMoon(end,browser)).kind,'not_native');
  assert.equal((await requestPreviousNewMoon(NaN,browser)).kind,'invalid_request');
});
test('does not execute accessor properties returned from an untrusted response',async()=>{
  let called=false;const hostile={...reply};
  Object.defineProperty(hostile,'status',{enumerable:true,get(){called=true;return 'ok';}});
  assert.equal((await requestPreviousNewMoon(end,port(hostile))).kind,'unavailable');
  assert.equal(called,false);
});
