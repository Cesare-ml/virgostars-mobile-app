import test from 'node:test';
import assert from 'node:assert/strict';
import {AccountFormDraftQueue} from '../src/app/astro/account-form-draft-queue.ts';

const id='11111111-1111-4111-8111-111111111111';
const binding='a'.repeat(64);
const draft=name=>({sourceChartId:id,name,utc:'2001-',timeZone:'UTC',occurrence:'',latitude:'0',longitude:'0',placeQuery:'',place:null});
const ready=(revision,value)=>({kind:'ready',state:{revision,draft:value,binding}});

test('rapid changes are serialized and later fields cannot be overwritten by an older reply',async()=>{
  const calls=[];let release;
  const queue=new AccountFormDraftQueue({revision:0,draft:null,binding},{read:async()=>ready(0,null),commit:async(revision,value)=>{
    calls.push({revision,value});if(calls.length===1) await new Promise(resolve=>release=resolve);return ready(revision+1,value);
  }},()=>{});
  queue.enqueue(draft('A'));queue.enqueue(draft('B'));queue.enqueue(draft('C'));
  release();assert.equal(await queue.flush(),true);
  assert.deepEqual(calls.map(call=>[call.revision,call.value.name]),[[0,'A'],[1,'C']]);
});
test('a lost reply is confirmed only by exact readback',async()=>{
  let state=ready(0,null),calls=0;
  const queue=new AccountFormDraftQueue(state.state,{commit:async(revision,value)=>{calls++;state=ready(revision+1,value);return {kind:'unconfirmed'};},read:async()=>state},()=>{});
  queue.enqueue(draft('A'));assert.equal(await queue.flush(),true);
  queue.enqueue(draft('B'));assert.equal(await queue.flush(),true);assert.equal(calls,2);assert.equal(state.state.revision,2);
});
test('a competing or unreadable version blocks subsequent writes instead of overwriting it',async()=>{
  let calls=0,status='idle';
  const queue=new AccountFormDraftQueue({revision:0,draft:null,binding},{commit:async()=>{calls++;return {kind:'unconfirmed'};},read:async()=>ready(1,draft('Other'))},value=>status=value);
  queue.enqueue(draft('Mine'));assert.equal(await queue.flush(),false);assert.equal(status,'blocked');
  queue.enqueue(draft('Later'));assert.equal(await queue.flush(),false);assert.equal(calls,1);
});
test('closing a session cancels the continuation of an outstanding write',async()=>{
  let release,calls=0;
  const queue=new AccountFormDraftQueue({revision:0,draft:null,binding},{commit:async()=>{calls++;await new Promise(resolve=>release=resolve);return ready(1,draft('A'));},read:async()=>ready(0,null)},()=>{});
  queue.enqueue(draft('A'));queue.enqueue(draft('B'));queue.close();release();assert.equal(await queue.flush(),false);assert.equal(calls,1);
});
test('retry verifies an uncertain write before sending the newer pending edit',async()=>{
  let state=ready(0,null),offline=true;const writes=[];
  const queue=new AccountFormDraftQueue(state.state,{commit:async(revision,value)=>{
    writes.push([revision,value.name]);if(offline) return {kind:'unconfirmed'};state=ready(revision+1,value);return state;
  },read:async()=>offline ? {kind:'unconfirmed'} : state},()=>{});
  queue.enqueue(draft('A'));assert.equal(await queue.flush(),false);queue.enqueue(draft('B'));
  offline=false;assert.equal(await queue.retry(),true);assert.equal(state.state.draft.name,'B');
  assert.deepEqual(writes,[[0,'A'],[0,'A'],[1,'B']]);
});
test('retry never rebases a pending edit over a competing revision',async()=>{
  let calls=0;
  const queue=new AccountFormDraftQueue({revision:0,draft:null,binding},{commit:async()=>{calls++;return {kind:'conflict'};},read:async()=>ready(1,draft('Other'))},()=>{});
  queue.enqueue(draft('Mine'));assert.equal(await queue.flush(),false);queue.enqueue(draft('Later'));
  assert.equal(await queue.retry(),false);assert.equal(calls,1);
});
test('a session switch cannot rebase or send the previous profile draft',async()=>{
  let commits=0;
  const queue=new AccountFormDraftQueue({revision:0,draft:null,binding},{commit:async()=>{commits++;return {kind:'unconfirmed'};},
    read:async()=>({kind:'ready',state:{revision:0,draft:null,binding:'b'.repeat(64)}})},()=>{});
  queue.enqueue(draft('Private'));assert.equal(await queue.flush(),false);
  assert.equal(await queue.retry(),false);assert.equal(commits,1);
});
test('only one recovery attempt can run while a read is pending',async()=>{
  let release,reads=0,commits=0,online=false;
  const queue=new AccountFormDraftQueue({revision:0,draft:null,binding},{
    commit:async(revision,value)=>{commits++;return online ? ready(revision+1,value) : {kind:'unconfirmed'};},
    read:async()=>{reads++;if(online) await new Promise(resolve=>release=resolve);return online ? ready(0,null) : {kind:'unconfirmed'};}
  },()=>{});
  queue.enqueue(draft('A'));assert.equal(await queue.flush(),false);online=true;
  const first=queue.retry();assert.equal(await queue.retry(),false);release();assert.equal(await first,true);
  assert.equal(reads,2);assert.equal(commits,2);
});
test('an unchanged confirmed form does not trigger a redundant write',async()=>{
  let commits=0;const initial=draft('A');
  const queue=new AccountFormDraftQueue({revision:1,draft:initial,binding},{commit:async()=>{commits++;return ready(2,initial);},read:async()=>ready(1,initial)},()=>{});
  queue.enqueue({...initial});assert.equal(await queue.flush(),true);assert.equal(commits,0);
});
