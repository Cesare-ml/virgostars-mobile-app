// Fictional offline charts; no private catalogue, birth data or ephemeris files.
import {chromium} from '../../astrological-charts/node_modules/playwright-core/index.mjs';
import {readFile} from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';

const root=path.resolve(process.env.VIRGOSTARS_SMOKE_ROOT || 'dist/virgostars-mobile/browser');
const browser=await chromium.launch({executablePath:process.env.CHROME_PATH || 'C:/Program Files/Google/Chrome/Application/chrome.exe',
  headless:true,args:['--use-angle=swiftshader','--enable-unsafe-swiftshader']});
try {
  const page=await browser.newPage({viewport:{width:390,height:844},locale:'it-IT'});
  const errors=[];
  page.on('pageerror',error=>errors.push(error.message));
  await page.route('**/*',async route=>{
    const url=new URL(route.request().url());if(url.hostname!=='localhost')return route.abort();
    const file=path.resolve(root,url.pathname==='/'?'index.html':decodeURIComponent(url.pathname.slice(1)));
    if(!file.startsWith(root+path.sep))return route.abort();
    try {await route.fulfill({status:200,contentType:({'.html':'text/html','.js':'text/javascript','.css':'text/css','.png':'image/png'})[path.extname(file)]??'application/octet-stream',body:await readFile(file)});}
    catch {await route.fulfill({status:404,body:''});}
  });
  await page.addInitScript(()=>{
    const nativeSetInterval=window.setInterval.bind(window),nativeClearInterval=window.clearInterval.bind(window),projectionTimers=new Set();
    window.setInterval=(fn,delay,...args)=>{const id=nativeSetInterval(fn,delay,...args);if(delay===100)projectionTimers.add(id);return id;};
    window.clearInterval=id=>{projectionTimers.delete(id);nativeClearInterval(id);};
    globalThis.projectionTimerCount=()=>projectionTimers.size;
    globalThis.isTauri=true;
    globalThis.__TAURI_INTERNALS__={invoke:async(command,args)=>{
      if(command==='runtime_info')return {schema_version:1,platform:'synthetic',mode:'prototype'};
      if(command==='startup_preference')return {protocolVersion:1,status:'ok',preference:{mode:'sky',chartId:null}};
      if(command==='device_preferences')return {protocolVersion:1,status:'ok',ui:null,chart:null};
      if(command==='chart_archive')return {protocolVersion:1,status:'ok',legacyPresent:false,charts:[
        {id:'11111111-1111-4111-8111-111111111111',name:'Confronto fittizio',utcIso:'2000-01-01T12:00:00.000Z',timeZone:'UTC',latMicro:0,lngMicro:0,placeName:'',createdAtMs:1,updatedAtMs:1},
        {id:'22222222-2222-4222-8222-222222222222',name:'Case comuni',utcIso:'1999-01-01T12:00:00.000Z',timeZone:'UTC',latMicro:0,lngMicro:0,placeName:'',createdAtMs:1,updatedAtMs:1},
        {id:'33333333-3333-4333-8333-333333333333',name:'Case diverse',utcIso:'1998-01-01T12:00:00.000Z',timeZone:'UTC',latMicro:0,lngMicro:0,placeName:'',createdAtMs:1,updatedAtMs:1}]};
      if(command==='synod_events') {
        globalThis.synodInstant=args.request.utcMillis;
        const start=args.request.utcMillis-60000;
        return {protocolVersion:1,status:'ok',records:[{body:'Mars',startMillis:start,phase:'R2',phaseStatus:'derived_from_recorded_thresholds',phaseStartsMillis:[start,start+10000,start+20000,start+30000]}]};
      }
      if(command==='calculate_chart') {
        (globalThis.chartRequests??=[]).push(args.request.utcIso);
        if(globalThis.deferComparison) {
          globalThis.deferComparison=false;
          await new Promise(resolve=>{globalThis.finishComparison=resolve;});
        }
        const ids=['Sun','Moon','Mercury','Venus','Mars','Jupiter','Saturn','Uranus','Neptune','Pluto'];
        const isCommon=args.request.utcIso.startsWith('1999-01-01'),isDifferent=args.request.utcIso.startsWith('1998-01-01'),start=isCommon?130:100;
        const house=id=>({id,cuspsDeg:Array.from({length:12},(_,i)=>(start+i*30)%360),ascendantDeg:start,mcDeg:10,armcDeg:10,vertexDeg:200});
        return {protocolVersion:1,status:'ok',provider:{id:'fixture',engineVersion:'test'},chart:{julianDayUt:2451545,
          bodies:ids.map((id,i)=>({id,longitudeDeg:isCommon && i===0?40:i*31%360,latitudeDeg:i+0.1,distanceAu:1,longitudeSpeed:1,latitudeSpeed:0,distanceSpeed:0,rightAscensionDeg:i*31%360,declinationDeg:i,ephemerisSource:'moshier'})),
          houses:isCommon?[house('egizia')]:isDifferent?[house('koch')]:[house('egizia'),house('placido')],unavailableBodies:[],unavailableHouseSystems:[]}};
      }
      throw Error('unsupported fixture command');
    }};
  });
  await page.goto('http://localhost/',{waitUntil:'domcontentloaded'});
  const menu=page.getByRole('navigation',{name:'Sezioni della carta'});
  const canvas=page.locator('vs-chart-wheel canvas');
  await canvas.waitFor({state:'visible',timeout:45000});
  await page.waitForTimeout(1000);
  const originalWheel=await canvas.screenshot();
  await menu.getByRole('button',{name:'Dodecatemori'}).click();
  await page.getByRole('button',{name:'Mostra dodecatemori nel grafico'}).click();
  await menu.getByRole('button',{name:'Grafico'}).click();
  await canvas.waitFor({state:'visible',timeout:45000});
  await page.waitForTimeout(1000);
  const projectedWheel=await canvas.screenshot();
  assert.equal(originalWheel.equals(projectedWheel),false,'dodecatemoria must visibly alter the wheel');
  await menu.getByRole('button',{name:'Dodecatemori'}).click();
  await page.getByLabel('Dodecatemorio da mostrare').selectOption('Moon');
  await menu.getByRole('button',{name:'Grafico'}).click();
  await canvas.waitFor({state:'visible',timeout:45000});
  await page.waitForTimeout(700);
  assert.equal((await canvas.screenshot()).equals(projectedWheel),false,'single projection must change the wheel');
  await page.waitForFunction(()=>globalThis.projectionTimerCount()===1);
  const radix=await page.locator('.chart-heading p').innerText();
  assert.equal(await page.getByRole('group',{name:'Tipo di confronto'}).getByRole('button',{name:'Tema',exact:true}).count(),0);
  await page.getByRole('button',{name:'Transiti',exact:true}).click();
  await page.getByRole('heading',{name:'Transiti sinodici'}).waitFor();
  assert.equal(await page.locator('.comparison-details').count(),0,'transit controls do not show comparison selection');
  const transitNav=page.getByRole('region',{name:'Navigazione transiti'});
  const initialTime=await transitNav.locator('.sky-current-time').innerText();
  const initialUtc=await page.evaluate(()=>globalThis.chartRequests.at(-1));
  await transitNav.getByRole('button',{name:'Avanti nel tempo'}).click();
  await page.waitForFunction(initial=>Date.parse(globalThis.chartRequests.at(-1))===Date.parse(initial)+240000,initialUtc);
  await page.waitForFunction(initial=>document.querySelector('.sky-current-time')?.textContent.trim()!==initial,initialTime);
  assert.equal(await page.locator('.chart-heading p').innerText(),radix,'transit navigation must not alter the radix');
  await transitNav.getByRole('button',{name:'Ripristina'}).click();
  await page.waitForFunction(initial=>document.querySelector('.sky-current-time')?.textContent.trim()===initial,initialTime);
  await page.getByRole('button',{name:'Mostra sinodi registrati'}).click();
  assert.equal(await page.evaluate(()=>globalThis.synodInstant),Date.parse(initialUtc));
  await page.getByRole('button',{name:/D1 ·/}).click();
  await page.waitForFunction(initial=>Date.parse(globalThis.chartRequests.at(-1))===Date.parse(initial)-60000,initialUtc);
  assert.equal(await page.locator('.chart-heading p').innerText(),radix,'synod selection must not alter the radix');
  await page.getByRole('button',{name:'Transiti',exact:true}).click();
  assert.equal(await page.getByRole('button',{name:'Transiti',exact:true}).getAttribute('aria-pressed'),'false');
  assert.equal(await page.getByRole('heading',{name:'Transiti sinodici'}).count(),0);
  await page.getByRole('button',{name:'Transiti',exact:true}).click();
  await page.getByRole('heading',{name:'Transiti sinodici'}).waitFor();
  await menu.getByRole('button',{name:'Aspetti'}).click();
  await page.waitForFunction(()=>globalThis.projectionTimerCount()===0);
  assert.match(await page.locator('.comparison-aspects').innerText(),/Transiti → tema/);
  await menu.getByRole('button',{name:'Grafico'}).click();
  await page.getByRole('button',{name:'Sinastria',exact:true}).click();
  assert.equal(await page.getByRole('heading',{name:'Transiti sinodici'}).count(),0);
  await page.getByLabel('Tema di confronto salvato').selectOption('22222222-2222-4222-8222-222222222222');
  await page.getByText('Sistema comune usato per la sinastria: egizia').waitFor();
  await menu.getByRole('button',{name:'Dodecatemori'}).click();
  assert.equal(await page.getByRole('button',{name:'Nascondi dodecatemori dal grafico'}).isDisabled(),true);
  assert.match(await page.locator('body').innerText(),/Dodecatemori sospesi durante la sinastria/);
  await menu.getByRole('button',{name:'Grafico'}).click();
  await page.waitForFunction(()=>globalThis.projectionTimerCount()===0);
  await canvas.waitFor({state:'visible',timeout:45000});
  assert.equal(await page.locator('vs-chart-wheel').getByRole('alert').count(),0);
  await menu.getByRole('button',{name:'Pianeti'}).click();
  const placement=page.locator('section').filter({has:page.getByRole('heading',{name:'Pianeti nelle case di sinastria'})});
  assert.match(await placement.innerText(),/Sole · Casa 8/);
  await placement.getByRole('button',{name:'Confronto → tema'}).click();
  assert.match(await placement.innerText(),/Sole · Casa 11/);
  await menu.getByRole('button',{name:'Aspetti'}).click();
  assert.match(await page.locator('.comparison-aspects').innerText(),/Confronto → tema/);
  await page.getByRole('group',{name:'Direzione della sinastria'}).getByRole('button',{name:'Tema → confronto'}).click();
  assert.match(await page.locator('.comparison-aspects').innerText(),/Tema → confronto/);
  await menu.getByRole('button',{name:'Grafico'}).click();
  await page.getByLabel('Tema di confronto salvato').selectOption('33333333-3333-4333-8333-333333333333');
  await page.getByRole('alert').filter({hasText:'non hanno un sistema di case comune'}).waitFor();
  assert.equal(await canvas.count(),0);
  await page.getByLabel('Tema di confronto salvato').selectOption('11111111-1111-4111-8111-111111111111');
  await canvas.waitFor({state:'visible',timeout:45000});
  await page.getByRole('button',{name:'Sinastria',exact:true}).click();
  assert.equal(await page.getByRole('button',{name:'Sinastria',exact:true}).getAttribute('aria-pressed'),'false');
  assert.equal(await page.getByLabel('Tema di confronto salvato').count(),0);
  await page.evaluate(()=>{globalThis.deferComparison=true;});
  await page.getByRole('button',{name:'Transiti',exact:true}).click();
  await page.waitForFunction(()=>typeof globalThis.finishComparison==='function');
  await page.getByRole('button',{name:'Transiti',exact:true}).click();
  await page.evaluate(()=>globalThis.finishComparison());
  await page.waitForTimeout(500);
  assert.equal(await page.getByRole('button',{name:'Transiti',exact:true}).getAttribute('aria-pressed'),'false');
  assert.equal(await page.getByRole('heading',{name:'Transiti sinodici'}).count(),0);
  await menu.getByRole('button',{name:'Dodecatemori'}).click();
  assert.equal(await page.getByRole('button',{name:'Nascondi dodecatemori dal grafico'}).getAttribute('aria-pressed'),'true');
  const bottom=page.getByRole('navigation',{name:'Navigation'});
  await bottom.getByRole('button',{name:'Opzioni'}).click();
  await page.getByRole('button',{name:'Pianeti e punti'}).click();
  await page.locator('vs-chart-settings').getByRole('button',{name:'Luna',exact:true}).click();
  await page.locator('vs-chart-settings').getByLabel('Mostra',{exact:true}).uncheck();
  await bottom.getByRole('button',{name:'Carta'}).click();
  await menu.getByRole('button',{name:'Dodecatemori'}).click();
  assert.equal(await page.getByLabel('Dodecatemorio da mostrare').inputValue(),'tutti');
  assert.equal(await page.getByLabel('Dodecatemorio da mostrare').locator('option[value="Moon"]').count(),0);
  assert.deepEqual(errors,[]);
  console.log('Synthetic transit navigation, synod selection and directional synastry smoke passed, including a stale calculation.');
} finally {await browser.close();}
