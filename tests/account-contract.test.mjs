import test from 'node:test';
import assert from 'node:assert/strict';
import { requestAccount } from '../src/app/native/account-contract.ts';
import {readFileSync} from 'node:fs';

const chart={id:'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa',name:'Tema fittizio',localDate:'2000-01-01',localTime:null,timeZone:null,placeName:'',latitudeMicrodegrees:null,longitudeMicrodegrees:null};
const transport = value => ({isNative:()=>true,invoke:async (command,args)=>{
  assert.equal(command,'account_control'); assert.deepEqual(args,{operation:'sync'}); return value;
}});
test('account sync returns only bounded read-only summaries without inventing birth time', async()=>{
  const result=await requestAccount(transport({version:1,status:'synced',charts:[chart]}),'sync');
  assert.equal(result.kind,'ready'); assert.equal(result.charts[0].localTime,null);
  assert.equal(result.charts[0].name,chart.name);
  const located={...chart,localTime:'12:34:56',timeZone:'Europe/Rome',latitudeMicrodegrees:41893000,longitudeMicrodegrees:12483000};
  const complete=await requestAccount(transport({version:1,status:'synced',charts:[located]}),'sync');
  assert.equal(complete.kind,'ready');assert.equal(complete.charts[0].latitudeMicrodegrees,41893000);
});
test('account rejects unknown fields, duplicate ids, credentials and malformed data', async()=>{
  for(const value of [
    {version:1,status:'synced',charts:[chart,chart]},
    {version:1,status:'synced',charts:[{...chart,notes:'private'}]},
    {version:1,status:'synced',charts:[{...chart,localTime:'unknown'}]},
    {version:1,status:'synced',charts:[{...chart,latitudeMicrodegrees:1}]},
    {version:1,status:'synced',charts:[{...chart,latitudeMicrodegrees:90000001,longitudeMicrodegrees:1}]},
    {version:1,status:'connected',charts:[chart]},
    {version:1,status:'connected',charts:null,accessToken:'never-accepted'},
    {version:2,status:'connected',charts:null},
  ]) assert.deepEqual(await requestAccount(transport(value),'sync'),{kind:'failure',reason:'unavailable'});
});
test('browser fallback and typed errors do not expose transport details', async()=>{
  assert.deepEqual(await requestAccount({isNative:()=>false,invoke:async()=>{throw Error('must not call');}},'sync'),{kind:'not_available'});
  assert.deepEqual(await requestAccount(transport({version:1,status:'network',charts:null}),'sync'),{kind:'failure',reason:'network'});
  assert.deepEqual(await requestAccount({isNative:()=>true,invoke:async()=>{throw Error('private transport details');}},'sync'),{kind:'not_available'});
});
test('persistent account states are explicit and never include private data',async()=>{
  for(const status of ['resume_available','recovery_required']) {
    const invoke=async(command,args)=>{assert.equal(command,'account_control');assert.deepEqual(args,{operation:'status'});return {version:1,status,charts:null};};
    assert.deepEqual(await requestAccount({isNative:()=>true,invoke},'status'),{kind:'ready',status,charts:[]});
    const unsafe=async()=>({version:1,status,charts:null,refreshToken:'unexpected'});
    assert.deepEqual(await requestAccount({isNative:()=>true,invoke:unsafe},'status'),{kind:'failure',reason:'unavailable'});
  }
  const invoke=async(command,args)=>{assert.equal(command,'account_control');assert.deepEqual(args,{operation:'resume'});return {version:1,status:'connected',charts:null};};
  assert.deepEqual(await requestAccount({isNative:()=>true,invoke},'resume'),{kind:'ready',status:'connected',charts:[]});
});
test('account command requires the explicit Android test capability',()=>{
  const config=JSON.parse(readFileSync(new URL('../src-tauri/tauri.android-account-experimental.conf.json',import.meta.url),'utf8'));
  const base=JSON.parse(readFileSync(new URL('../src-tauri/tauri.conf.json',import.meta.url),'utf8'));
  const capability=config.app.security.capabilities[0];
  assert.deepEqual(capability.windows,['main']);assert.deepEqual(capability.platforms,['android']);
  assert.equal(capability.permissions.filter(p=>p==='allow-account-control').length,1);
  for(const permission of ['allow-moment-shortcut-peek','allow-moment-shortcut-ack','allow-calculate-fixed-stars','allow-previous-new-moon','allow-synod-events']) assert.ok(capability.permissions.includes(permission));
  assert.deepEqual(base.app.security.capabilities,['default']);
  assert.ok(capability.permissions.every(p=>p==='core:default' || p.startsWith('allow-')));
});
