import assert from 'node:assert/strict';
// This test writes and deletes one fictional chart; use a disposable emulator only.
if (process.env.VIRGOSTARS_ANDROID_COMPARISON_TEST !== '1') throw Error('Use a disposable emulator and explicitly enable the comparison test');
const port=process.env.VIRGOSTARS_WEBVIEW_PORT;
if (!/^\d{1,5}$/.test(port ?? '')) throw Error('Missing local forwarded WebView port');
const targets=await (await fetch(`http://127.0.0.1:${port}/json`)).json();
const target=targets.find(item=>item.type==='page' && item.webSocketDebuggerUrl);
if (!target) throw Error('No WebView target');
const socket=new WebSocket(target.webSocketDebuggerUrl);
await new Promise((resolve,reject)=>{socket.onopen=resolve;socket.onerror=reject;});
const expression=`(async()=>{
  const wait=async fn=>{for(let i=0;i<400;i++){const value=fn();if(value)return value;await new Promise(r=>setTimeout(r,150));}throw Error('Timed out waiting for comparison UI');};
  const button=(root,names)=>[...root.querySelectorAll('button')].find(b=>names.includes(b.textContent.trim()));
  const click=async(root,names)=>{const b=await wait(()=>button(root,names));await wait(()=>!b.disabled);b.click();};
  const id=crypto.randomUUID();
  const invoke=window.__TAURI_INTERNALS__.invoke;
  const sample=await invoke('calculate_chart',{request:{protocolVersion:1,utcIso:'2000-01-01T12:00:00.000Z',latMicro:0,lngMicro:0}});
  if(sample.status!=='ok' || sample.provider?.id!=='swiss_ephemeris')throw Error('Expected local Swiss test provider');
  const existing=await invoke('chart_archive',{request:{protocolVersion:1,operation:'list'}});
  if(existing.status!=='ok' || existing.charts.some(chart=>chart.id===id))throw Error('Cannot safely create synthetic archive fixture');
  const saved=await invoke('chart_archive',{request:{protocolVersion:1,operation:'save',chart:{id,name:'Synthetic comparison',utcIso:'2000-01-01T12:00:00.000Z',timeZone:'UTC',latMicro:0,lngMicro:0,placeName:''}}});
  if(saved.status!=='ok')throw Error('Synthetic archive fixture could not be saved: '+saved.status);
  try {
    await wait(()=>document.querySelector('.chart-menu'));
    const panel=()=>document.querySelector('.chart-menu');
    await click(panel(),['Grafico','Chart']);
    await wait(()=>document.querySelector('vs-chart-wheel canvas'));
    await click(document,['Transiti','Transits']);
    await click(document,['Usa cielo attuale','Use current sky']);
    await wait(()=>[...document.querySelectorAll('p')].some(p=>/Confronto: Cielo attuale|Comparison: Current sky/.test(p.textContent)));
    await click(panel(),['Aspetti','Aspects']);
    await wait(()=>/Transiti → tema|Transits → chart/.test(document.querySelector('.comparison-aspects')?.textContent || ''));
    if(!document.querySelector('.comparison-aspects li'))throw Error('Transit aspect rows missing');
    await click(panel(),['Grafico','Chart']);
    await click(document,['Sinastria','Synastry']);
    const select=await wait(()=>[...document.querySelectorAll('label')].find(l=>/Tema di confronto salvato|Saved comparison chart/.test(l.textContent))?.querySelector('select'));
    await wait(()=>[...select.options].some(o=>o.value===id));
    select.value=id;select.dispatchEvent(new Event('change',{bubbles:true}));
    await wait(()=>[...document.querySelectorAll('p')].some(p=>p.textContent.includes('Synthetic comparison')));
    await click(panel(),['Aspetti','Aspects']);
    const group=await wait(()=>document.querySelector('[aria-label="Direzione della sinastria"], [aria-label="Synastry direction"]'));
    await click(group,['Confronto → tema','Comparison → chart']);
    await wait(()=>/Confronto → tema|Comparison → chart/.test(document.querySelector('.comparison-aspects')?.textContent || ''));
    if(!document.querySelector('.comparison-aspects li'))throw Error('Synastry aspect rows missing');
    await click(panel(),['Pianeti','Planets']);
    const houseHeading=await wait(()=>[...document.querySelectorAll('h2')].find(h=>/Pianeti nelle case di sinastria|Planets in synastry houses/.test(h.textContent)));
    const houseCard=houseHeading.closest('section');
    const hasHouse=()=>[...houseCard.querySelectorAll('li')].some(li=>/(Casa|House) (?:[1-9]|1[0-2])\\b/.test(li.textContent));
    await wait(hasHouse);
    await click(houseCard,['Tema → confronto','Chart → comparison']);
    await wait(()=>button(houseCard,['Tema → confronto','Chart → comparison'])?.getAttribute('aria-pressed')==='true' && hasHouse());
    return {provider:sample.provider.id,transits:true,synastry:true,directions:true,housePlacements:true};
  } finally {
    const deleted=await invoke('chart_archive',{request:{protocolVersion:1,operation:'delete',id}});
    if(deleted.status!=='ok' || deleted.charts.some(chart=>chart.id===id))throw Error('Synthetic archive fixture was not removed');
  }
})()`;
const result=await new Promise((resolve,reject)=>{
  const timer=setTimeout(()=>reject(Error('Android comparison smoke timed out')),120000);
  socket.onmessage=event=>{const reply=JSON.parse(event.data);if(reply.id!==1)return;clearTimeout(timer);
    if(reply.error||reply.result?.exceptionDetails)reject(Error(JSON.stringify(reply.error ?? reply.result.exceptionDetails)));else resolve(reply.result.result.value);};
  socket.send(JSON.stringify({id:1,method:'Runtime.evaluate',params:{expression,awaitPromise:true,returnByValue:true}}));
});
socket.close();
assert.deepEqual(result,{provider:'swiss_ephemeris',transits:true,synastry:true,directions:true,housePlacements:true});
console.log('Android emulator: synthetic archived comparison, transits, directional synastry and house placements passed with the local Swiss test provider.');
