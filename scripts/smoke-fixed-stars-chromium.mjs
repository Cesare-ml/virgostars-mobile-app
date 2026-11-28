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
    globalThis.isTauri=true;
    globalThis.__TAURI_INTERNALS__={invoke:async(command,args)=>{
      if(command==='runtime_info')return {schema_version:1,platform:'synthetic',mode:'prototype'};
      if(command==='ephemeris_status')return {available:true,installedBytes:null,startJulianDayTdb:null,endJulianDayTdb:null,usno:null,chiron:null};
      if(command==='startup_preference')return {protocolVersion:1,status:'ok',preference:{mode:'sky',chartId:null}};
      if(command==='device_preferences')return {protocolVersion:1,status:'ok',ui:null,chart:null};
      if(command==='chart_archive')return {protocolVersion:1,status:'ok',legacyPresent:false,charts:[
        {id:'11111111-1111-4111-8111-111111111111',name:'Confronto fittizio',utcIso:'2000-01-01T12:00:00.000Z',timeZone:'UTC',latMicro:0,lngMicro:0,placeName:'',createdAtMs:1,updatedAtMs:1},
        {id:'22222222-2222-4222-8222-222222222222',name:'Case comuni',utcIso:'1999-01-01T12:00:00.000Z',timeZone:'UTC',latMicro:0,lngMicro:0,placeName:'',createdAtMs:1,updatedAtMs:1},
        {id:'33333333-3333-4333-8333-333333333333',name:'Case diverse',utcIso:'1998-01-01T12:00:00.000Z',timeZone:'UTC',latMicro:0,lngMicro:0,placeName:'',createdAtMs:1,updatedAtMs:1}]};
      if(command==='calculate_chart') {
        globalThis.starChartCalls=(globalThis.starChartCalls||0)+1;
        if(globalThis.failChart) throw Error('fictional calculation failure');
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
      if(command==='ephemeris_import_begin') {if(args.kind!==undefined && args.kind!=='stars')throw Error('wrong import kind');globalThis.fixtureImportKind=args.kind ?? 'de441';return 41;}
      if(command==='ephemeris_import_chunk' || command==='ephemeris_import_cancel')return null;
      if(command==='ephemeris_import_finish') {if(globalThis.deferImport){globalThis.deferImport=false;await new Promise(resolve=>{globalThis.finishImport=resolve;});}if(globalThis.failStarImport)throw 'invalid_file';if(globalThis.fixtureImportKind==='stars')globalThis.starCatalogInstalled=true;return null;}
      if(command==='previous_new_moon') {
        if(globalThis.deferMoon){globalThis.deferMoon=false;await new Promise(resolve=>{globalThis.finishMoon=resolve;});}
        return {protocolVersion:1,status:'ok',julianDayUt:args.request.julianDayUt-5,longitudeDeg:285};
      }
      if(command==='calculate_fixed_stars') {
        if(globalThis.deferStars){globalThis.deferStars=false;await new Promise(resolve=>{globalThis.finishStars=resolve;});}
        if(!globalThis.starCatalogInstalled)return {protocolVersion:1,status:'catalog_missing',catalog:'none',unavailableCount:0,stars:[]};
        return {protocolVersion:1,status:'ok',catalog:'catalog',unavailableCount:0,stars:Array.from({length:120},(_,i)=>({
          id:i+1,name:'Example '+i,longitudeDeg:i,latitudeDeg:1,magnitude:i===119?null:i===118?2:i%3,approximate:true,constellation:'Fixture',trueAltitudeDeg:10,azimuthSouthWestDeg:270}))};
      }
      throw Error('unsupported fixture command');
    }};
  });
  await page.goto('http://localhost/',{waitUntil:'domcontentloaded'});
  const menu=page.getByRole('navigation',{name:'Sezioni della carta'});
  await page.locator('vs-chart-wheel canvas').waitFor({state:'visible',timeout:45000});
  const initialCalls=await page.evaluate(()=>globalThis.starChartCalls);
  await page.getByRole('button',{name:'Avanti nel tempo'}).click();
  await page.waitForFunction(previous=>globalThis.starChartCalls>previous,initialCalls);
  await page.waitForFunction(()=>!document.querySelector('.sky-quick-actions button:last-child')?.disabled);
  await menu.getByRole('button',{name:'Strumenti'}).click();
  const lots=page.locator('.lots-card');
  await lots.getByRole('button',{name:'Mostra risultati'}).click();
  assert.match(await lots.innerText(),/Metodo sperimentale Studio/);
  assert.match(await lots.innerText(),/Daimon/);
  assert.match(await lots.innerText(),/Tyche/);
  assert.match(await lots.innerText(),/Padre[\s\S]*ASC\+SOLE-SATURNO/);
  assert.match(await lots.innerText(),/finché non viene calcolata/);
  await lots.getByLabel('Gruppo formule').selectOption('4');
  assert.equal(await lots.locator('li').filter({hasText:'esito'}).count(),0);
  await lots.getByRole('button',{name:'Calcola luna nuova precedente'}).click();
  await lots.getByText('Luna nuova precedente calcolata con il provider locale; risultato sperimentale.').waitFor();
  assert.equal(await lots.locator('li').filter({hasText:'esito'}).count(),1);
  await lots.getByLabel('Gruppo formule').selectOption('8');
  assert.equal(await lots.locator('li').filter({hasText:'tempo della morte'}).count(),1);
  // A new chart discards a ready lunar result, even when the synthetic JD repeats.
  await menu.getByRole('button',{name:'Grafico'}).click();
  const beforeMoonChange=await page.evaluate(()=>globalThis.starChartCalls);
  await page.getByRole('button',{name:'Avanti nel tempo'}).click();
  await page.waitForFunction(previous=>globalThis.starChartCalls>previous,beforeMoonChange);
  await menu.getByRole('button',{name:'Strumenti'}).click();
  assert.match(await lots.innerText(),/finché non viene calcolata/);
  assert.equal(await lots.locator('li').filter({hasText:'tempo della morte'}).count(),0);
  // A delayed response from an earlier chart must not populate the new chart.
  await page.evaluate(()=>{globalThis.deferMoon=true;});
  await lots.getByRole('button',{name:'Calcola luna nuova precedente'}).click();
  await page.waitForFunction(()=>typeof globalThis.finishMoon==='function');
  const earlyBottom=page.getByRole('navigation',{name:'Navigation'});
  await earlyBottom.getByRole('button',{name:'Opzioni'}).click();
  await page.getByRole('button',{name:'Effemeridi DE441'}).click();
  assert.equal(await page.getByLabel('Importa file DE441').isDisabled(),true);
  await earlyBottom.getByRole('button',{name:'Carta'}).click();
  await menu.getByRole('button',{name:'Grafico'}).click();
  const beforeDelayedMoon=await page.evaluate(()=>globalThis.starChartCalls);
  await page.getByRole('button',{name:'Avanti nel tempo'}).click();
  await page.waitForFunction(previous=>globalThis.starChartCalls>previous,beforeDelayedMoon);
  await page.evaluate(()=>globalThis.finishMoon());
  await menu.getByRole('button',{name:'Strumenti'}).click();
  await lots.getByRole('button',{name:'Calcola luna nuova precedente'}).waitFor({state:'visible'});
  await page.waitForFunction(()=>Array.from(document.querySelectorAll('.lots-card button')).some(b=>b.textContent.includes('Calcola luna nuova precedente') && !b.disabled));
  assert.match(await lots.innerText(),/finché non viene calcolata/);
  assert.equal(await lots.locator('li').filter({hasText:'tempo della morte'}).count(),0);
  await lots.getByLabel('Gruppo formule').selectOption('essentials');
  await lots.getByRole('button',{name:'Nascondi risultati'}).click();
  const stars=page.locator('.fixed-stars');
  await stars.getByRole('button',{name:'Calcola stelle del tema'}).click();
  await stars.getByText('Importa prima un catalogo compatibile.').waitFor();
  const input=stars.locator('input[type=file]');
  const file={name:'fictional.json',mimeType:'application/json',buffer:Buffer.from('{"synthetic":true}')};
  await input.setInputFiles(file);
  await stars.getByText('Catalogo installato. Calcola le stelle.').waitFor();
  await stars.getByRole('button',{name:'Calcola stelle del tema'}).click();
  await stars.getByText('Mostrate le prime 100 corrispondenze su 120.').waitFor();
  assert.equal(await stars.locator('li').count(),100);
  const first=stars.locator('li').filter({hasText:'Example 0'});
  await first.locator('summary').click();
  assert.match(await first.innerText(),/Contatti natali[\s\S]*Sole/);
  const contactsOnly=stars.getByLabel('Solo stelle con contatti');
  const longitudeOrb=stars.getByLabel('Orbita congiunzioni (0: disattivate)');
  const axisOrb=stars.getByLabel('Orbita assi (0: disattivati)');
  await contactsOnly.check();
  assert.ok(await stars.locator('li').count()<100);
  assert.equal(await stars.locator('li').filter({hasText:'Example 5'}).count(),0);
  await longitudeOrb.fill('0'); await longitudeOrb.blur();
  await axisOrb.fill('0'); await axisOrb.blur();
  assert.match(await stars.locator('li').innerText(),/Nessuna stella disponibile/);
  await contactsOnly.uncheck();
  await longitudeOrb.fill('1'); await longitudeOrb.blur();
  await axisOrb.fill('1'); await axisOrb.blur();
  // The synthetic Moon is at 31° and its calculated dodecatemorion is 43°;
  // Example 43 has no natal conjunction but does have the projected one.
  const search=stars.getByLabel('Cerca stella o costellazione');
  const projections=stars.getByLabel('Includi contatti con i dodecatemori');
  await search.fill('Example 43');
  await contactsOnly.check();
  assert.match(await stars.locator('li').innerText(),/Nessuna stella disponibile/);
  await projections.check();
  const projected=stars.locator('li').filter({hasText:'Example 43'});
  await projected.locator('summary').click();
  assert.match(await projected.innerText(),/Contatti natali\s+—[\s\S]*Contatti con dodecatemori\s+Luna/);
  const projectionPoint=stars.getByLabel('Dodecatemorio per i contatti');
  await projectionPoint.selectOption('Sun');
  assert.match(await stars.locator('li').innerText(),/Nessuna stella disponibile/);
  await projectionPoint.selectOption('Moon');
  assert.match(await stars.locator('li').innerText(),/Example 43/);
  await menu.getByRole('button',{name:'Grafico'}).click();
  await page.getByRole('button',{name:'Mostra dodecatemori nel grafico'}).click();
  assert.equal(await page.getByLabel('Dodecatemorio da mostrare').inputValue(),'Moon');
  await page.getByRole('button',{name:'Nascondi dodecatemori dal grafico'}).click();
  await menu.getByRole('button',{name:'Strumenti'}).click();
  assert.equal(await projectionPoint.inputValue(),'Moon');
  await longitudeOrb.fill('0'); await longitudeOrb.blur();
  assert.match(await stars.locator('li').innerText(),/Nessuna stella disponibile/);
  await longitudeOrb.fill('1'); await longitudeOrb.blur();
  await projectionPoint.selectOption('tutti');
  await projections.uncheck();
  await contactsOnly.uncheck();
  await stars.getByLabel('Cerca stella o costellazione').fill('Example 119');
  assert.equal(await stars.locator('li').count(),1);
  assert.match(await stars.locator('li').innerText(),/Example 119/);
  await menu.getByRole('button',{name:'Grafico'}).click();
  const canvas=page.locator('vs-chart-wheel canvas');
  await canvas.waitFor({state:'visible',timeout:45000});
  const withoutStars=await canvas.screenshot();
  await menu.getByRole('button',{name:'Strumenti'}).click();
  await stars.getByRole('button',{name:'Mostra stelle sul grafico'}).click();
  assert.match(await stars.innerText(),/al massimo le prime 32 corrispondenze/);
  await menu.getByRole('button',{name:'Grafico'}).click();
  await canvas.waitFor({state:'visible',timeout:45000});
  const withStars=await canvas.screenshot();
  assert.equal(withStars.equals(withoutStars),false,'an enabled fictional star must change the natal wheel');
  await menu.getByRole('button',{name:'Strumenti'}).click();
  const magnitude=stars.getByLabel('Magnitudine massima (vuoto: tutte)');
  const unknown=stars.getByLabel('Includi magnitudine sconosciuta');
  await magnitude.fill('1');await magnitude.blur();
  assert.match(await stars.locator('li').innerText(),/Example 119/);
  await unknown.uncheck();
  assert.match(await stars.locator('li').innerText(),/Nessuna stella disponibile/);
  await unknown.check();
  await stars.getByLabel('Cerca stella o costellazione').fill('Example 118');
  assert.match(await stars.locator('li').innerText(),/Nessuna stella disponibile/);
  await magnitude.fill('2');await magnitude.blur();
  await stars.locator('summary').click();
  assert.match(await stars.locator('li').innerText(),/Magnitudine\s+2/);
  assert.match(await stars.locator('li').innerText(),/Azimut \(nord verso est\)\s+90\.0000°/);
  await magnitude.fill('');await magnitude.blur();
  await stars.getByLabel('Cerca stella o costellazione').fill('Example 119');
  await page.evaluate(()=>{globalThis.failStarImport=true;});
  await input.setInputFiles({name:'invalid.json',mimeType:'application/json',buffer:Buffer.from('bad')});
  await stars.getByText('Importazione non riuscita: il catalogo precedente è conservato.').waitFor();
  assert.match(await stars.locator('li').innerText(),/Example 119/);
  await page.evaluate(()=>{globalThis.failStarImport=false;});
  await menu.getByRole('button',{name:'Grafico'}).click();
  await page.getByRole('button',{name:'Transiti',exact:true}).click();
  await page.getByRole('button',{name:'Usa cielo attuale'}).click();
  await page.getByText('Confronto: Cielo attuale',{exact:false}).waitFor();
  await canvas.waitFor({state:'visible',timeout:45000});
  const transitWithPreference=await canvas.screenshot();
  await menu.getByRole('button',{name:'Strumenti'}).click();
  await stars.getByRole('button',{name:'Nascondi stelle dal grafico'}).click();
  await menu.getByRole('button',{name:'Grafico'}).click();
  await canvas.waitFor({state:'visible',timeout:45000});
  assert.equal((await canvas.screenshot()).equals(transitWithPreference),true,'star markers must be suspended for transits');
  await menu.getByRole('button',{name:'Strumenti'}).click();
  await stars.getByRole('button',{name:'Mostra stelle sul grafico'}).click();
  await menu.getByRole('button',{name:'Grafico'}).click();
  await page.getByRole('button',{name:'Sinastria',exact:true}).click();
  await page.getByLabel('Tema di confronto salvato').selectOption('11111111-1111-4111-8111-111111111111');
  await page.getByText('Confronto: Confronto fittizio',{exact:false}).waitFor();
  await canvas.waitFor({state:'visible',timeout:45000});
  const synastryWithPreference=await canvas.screenshot();
  await menu.getByRole('button',{name:'Strumenti'}).click();
  await stars.getByRole('button',{name:'Nascondi stelle dal grafico'}).click();
  await menu.getByRole('button',{name:'Grafico'}).click();
  await canvas.waitFor({state:'visible',timeout:45000});
  assert.equal((await canvas.screenshot()).equals(synastryWithPreference),true,'star markers must be suspended for synastry');
  await menu.getByRole('button',{name:'Strumenti'}).click();
  await stars.getByRole('button',{name:'Mostra stelle sul grafico'}).click();
  await menu.getByRole('button',{name:'Grafico'}).click();
  await page.getByRole('button',{name:'Transiti',exact:true}).click();
  await page.getByRole('button',{name:'Usa cielo attuale'}).click();
  await page.getByText('Confronto: Cielo attuale',{exact:false}).waitFor();
  await menu.getByRole('button',{name:'Strumenti'}).click();
  await page.evaluate(()=>{globalThis.deferStars=true;});
  await stars.getByRole('button',{name:'Calcola stelle del tema'}).click();
  await page.waitForFunction(()=>typeof globalThis.finishStars==='function');
  const bottom=page.getByRole('navigation',{name:'Navigation'});
  await bottom.getByRole('button',{name:'Opzioni'}).click();
  await page.getByRole('button',{name:'Effemeridi DE441'}).click();
  const de441=page.getByLabel('Importa file DE441');
  assert.equal(await de441.isDisabled(),true);
  await page.evaluate(()=>{globalThis.finishStars();globalThis.finishStars=null;});
  await page.waitForFunction(()=>!document.querySelector('.option-detail input[type=file]')?.disabled);
  await page.evaluate(()=>{globalThis.failStarImport=true;});
  await de441.setInputFiles({name:'invalid.eph',buffer:Buffer.from('bad')});
  await page.getByText('File non valido o incompleto per questo motore.').waitFor();
  await bottom.getByRole('button',{name:'Carta'}).click();
  assert.equal(await page.getByRole('button',{name:'Ricalcola questo tema'}).count(),0);
  assert.match(await stars.locator('li').innerText(),/Example 119/);
  await menu.getByRole('button',{name:'Grafico'}).click();
  await page.getByText('Confronto: Cielo attuale',{exact:false}).waitFor();
  await menu.getByRole('button',{name:'Strumenti'}).click();
  await lots.getByRole('button',{name:'Mostra risultati'}).click();
  await lots.getByRole('button',{name:'Calcola luna nuova precedente'}).click();
  await lots.getByText('Luna nuova precedente calcolata con il provider locale; risultato sperimentale.').waitFor();
  await bottom.getByRole('button',{name:'Opzioni'}).click();
  await page.getByRole('button',{name:'Effemeridi DE441'}).click();
  await page.evaluate(()=>{globalThis.failStarImport=false;});
  await page.evaluate(()=>{globalThis.deferImport=true;});
  await de441.setInputFiles({name:'fictional.eph',buffer:Buffer.from('fake')});
  await page.waitForFunction(()=>typeof globalThis.finishImport==='function');
  assert.equal(await bottom.getByRole('button',{name:'Carta'}).isDisabled(),true);
  await page.evaluate(()=>globalThis.finishImport());
  await page.getByText('File installato. Ricalcola le carte già aperte per usare i nuovi dati.').waitFor();
  await bottom.getByRole('button',{name:'Carta'}).click();
  const refresh=page.getByRole('button',{name:'Ricalcola questo tema'});
  await refresh.waitFor();
  await menu.getByRole('button',{name:'Grafico'}).click();
  assert.equal(await page.getByRole('button',{name:'Transiti',exact:true}).isDisabled(),true);
  assert.equal(await page.getByRole('button',{name:'Tema',exact:true}).getAttribute('aria-pressed'),'true');
  assert.equal(await page.getByText('Confronto: Cielo attuale',{exact:false}).count(),0);
  await menu.getByRole('button',{name:'Strumenti'}).click();
  assert.equal(await stars.locator('li').count(),0);
  assert.equal(await stars.getByRole('button',{name:'Calcola stelle del tema'}).isDisabled(),true);
  assert.equal(await lots.getByText('Luna nuova precedente calcolata con il provider locale; risultato sperimentale.').count(),0);
  assert.match(await lots.innerText(),/Risultati non disponibili/);
  await page.evaluate(()=>{globalThis.failChart=true;});
  await refresh.click();
  await page.getByText('Ricalcolo non disponibile: il tema precedente è conservato.').waitFor();
  assert.equal(await stars.getByRole('button',{name:'Calcola stelle del tema'}).isDisabled(),true);
  await page.evaluate(()=>{globalThis.failChart=false;});
  await refresh.click();
  await refresh.waitFor({state:'detached'});
  await menu.getByRole('button',{name:'Grafico'}).click();
  await page.getByRole('button',{name:'Ripristina',exact:true}).click();
  await refresh.waitFor();
  assert.equal(await page.getByRole('button',{name:'Transiti',exact:true}).isDisabled(),true);
  await refresh.click();
  await refresh.waitFor({state:'detached'});
  await menu.getByRole('button',{name:'Strumenti'}).click();
  assert.match(await lots.innerText(),/finché non viene calcolata/);
  await stars.getByRole('button',{name:'Calcola stelle del tema'}).click();
  assert.match(await stars.locator('li').innerText(),/Example 119/);
  await input.setInputFiles(file);
  await stars.getByText('Catalogo installato. Calcola le stelle.').waitFor();
  assert.equal(await stars.locator('li').count(),0);
  await page.evaluate(()=>{globalThis.deferStars=true;});
  await stars.getByRole('button',{name:'Calcola stelle del tema'}).click();
  await page.waitForFunction(()=>typeof globalThis.finishStars==='function');
  const calls=await page.evaluate(()=>globalThis.starChartCalls);
  await menu.getByRole('button',{name:'Grafico'}).click();
  await page.getByRole('button',{name:'Adesso',exact:true}).click();
  await page.waitForFunction(previous=>globalThis.starChartCalls>previous,calls);
  await page.evaluate(()=>globalThis.finishStars());
  await menu.getByRole('button',{name:'Strumenti'}).click();
  await page.waitForTimeout(300);
  assert.equal(await stars.locator('li').count(),0);
  assert.deepEqual(errors,[]);
  console.log('Synthetic fixed-star filtering, position details, import and ephemeris refresh smoke passed.');
} finally {await browser.close();}
