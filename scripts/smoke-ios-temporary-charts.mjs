// Synthetic WebView contract: no personal data, ephemerides or private catalogues.
import {chromium} from '../../astrological-charts/node_modules/playwright-core/index.mjs';
import {readFile} from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';

const root=path.resolve(process.env.VIRGOSTARS_SMOKE_ROOT || 'dist/virgostars-mobile/browser');
const browser=await chromium.launch({executablePath:process.env.CHROME_PATH || 'C:/Program Files/Google/Chrome/Application/chrome.exe',
  headless:true,args:['--use-angle=swiftshader','--enable-unsafe-swiftshader']});
try {
  const page=await browser.newPage({viewport:{width:390,height:844},locale:'it-IT'});
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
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
      if(command==='runtime_info')return {schema_version:1,platform:'ios',mode:'prototype'};
      if(command==='device_preferences')return {protocolVersion:1,status:'ok',ui:null,chart:null};
      if(command==='startup_preference')return {protocolVersion:1,status:'ok',preference:{mode:'sky',chartId:null}};
      if(command==='ephemeris_status')return {available:true,installedBytes:null,startJulianDayTdb:null,endJulianDayTdb:null,usno:null,chiron:null};
      if(command==='ephemeris_import_begin')return 1;
      if(command==='ephemeris_import_chunk' || command==='ephemeris_import_finish' || command==='ephemeris_import_cancel')return null;
      if(command==='chart_archive') {globalThis.archiveRequests=(globalThis.archiveRequests||[]).concat(args.request.operation);throw Error('iOS archive unavailable');}
      if(command==='calculate_chart') {
        globalThis.chartRequests=(globalThis.chartRequests||[]).concat(args.request);
        if(globalThis.failNextCalculation){globalThis.failNextCalculation=false;return {protocolVersion:1,status:'calculation_failed'};}
        const ids=['Sun','Moon','Mercury','Venus','Mars','Jupiter','Saturn','Uranus','Neptune','Pluto'];
        const offset=args.request.utcIso.startsWith('2000')?0:15;
        const house={id:'egizia',cuspsDeg:Array.from({length:12},(_,i)=>(100+i*30)%360),ascendantDeg:100,mcDeg:10,armcDeg:10,vertexDeg:200};
        return {protocolVersion:1,status:'ok',provider:{id:'fixture',engineVersion:'test'},chart:{julianDayUt:2451545,
          bodies:ids.map((id,i)=>({id,longitudeDeg:(offset+i*31)%360,latitudeDeg:i+0.1,distanceAu:1,longitudeSpeed:1,latitudeSpeed:0,distanceSpeed:0,rightAscensionDeg:i*31%360,declinationDeg:i,ephemerisSource:'moshier'})),
          houses:[house],unavailableBodies:[],unavailableHouseSystems:[]}};
      }
      throw Error('unsupported fixture command');
    }};
  });
  await page.goto('http://localhost/',{waitUntil:'domcontentloaded'});
  await page.locator('vs-chart-wheel canvas').waitFor({state:'visible',timeout:45000});
  const bottom=page.getByRole('navigation',{name:'Navigation'});
  const menu=page.getByRole('navigation',{name:'Sezioni della carta'});
  const newChart=async(name,date)=>{
    await bottom.getByRole('button',{name:'Archivio'}).click();
    await page.getByRole('button',{name:'Nuovo tema'}).click();
    await page.getByText('Il tema sarà temporaneo',{exact:false}).waitFor();
    await page.getByLabel('Nome del tema',{exact:true}).fill(name);
    await page.getByLabel('Data e ora locali').fill(date);
    await page.getByLabel('Fuso orario IANA (es. Europe/Rome)').fill('UTC');
    await page.getByLabel('Latitudine (nord positiva)').fill('41');
    await page.getByLabel('Longitudine (est positiva)').fill('12');
  };
  await newChart('Alfa fittizia','2000-01-01T12:00');
  await page.evaluate(()=>{globalThis.failNextCalculation=true;});
  await page.getByRole('button',{name:'Calcola tema',exact:true}).click();
  await page.getByText('Impossibile calcolare il tema.',{exact:false}).waitFor();
  assert.equal(await page.getByRole('heading',{name:'Nuovo tema'}).count(),1);
  await page.getByRole('button',{name:'Calcola tema',exact:true}).click();
  await page.getByRole('heading',{name:'Alfa fittizia'}).waitFor();
  await page.getByText('Tema temporaneo: non è salvato sul dispositivo.').waitFor();
  await menu.getByRole('button',{name:'Strumenti'}).click();
  await page.getByRole('button',{name:'Aggiungi ai temi temporanei'}).click();
  await newChart('Beta fittizia','2001-01-01T12:00');
  await page.getByRole('button',{name:'Calcola tema',exact:true}).click();
  await page.getByRole('heading',{name:'Beta fittizia'}).waitFor();
  await page.getByRole('button',{name:'Sinastria',exact:true}).click();
  await page.getByLabel('Tema temporaneo di confronto').selectOption({label:'Alfa fittizia'});
  await page.getByText('Confronto: Alfa fittizia',{exact:false}).waitFor();
  await menu.getByRole('button',{name:'Aspetti'}).click();
  await page.getByRole('group',{name:'Direzione della sinastria'}).getByRole('button',{name:'Confronto → tema'}).click();
  await bottom.getByRole('button',{name:'Opzioni'}).click();
  await page.getByRole('button',{name:'Effemeridi DE441'}).click();
  await page.getByLabel('Importa file DE441').setInputFiles({name:'fictional.eph',buffer:Buffer.from('fixture')});
  await page.getByText('File installato. Ricalcola le carte già aperte per usare i nuovi dati.').waitFor();
  await bottom.getByRole('button',{name:'Archivio'}).click();
  const session=page.locator('.session-row').filter({hasText:'Alfa fittizia'});
  assert.match(await session.innerText(),/da ricalcolare/);
  await session.getByRole('button',{name:'Apri'}).click();
  await page.getByRole('button',{name:'Ricalcola questo tema'}).click();
  await page.getByRole('button',{name:'Ricalcola questo tema'}).waitFor({state:'detached'});
  await menu.getByRole('button',{name:'Strumenti'}).click();
  const add=page.getByRole('button',{name:'Aggiungi ai temi temporanei'});
  for(let i=0;i<19;i++) await add.click();
  assert.equal(await add.isDisabled(),true);
  await page.getByText('Limite di 20 temi temporanei raggiunto.').waitFor();
  await bottom.getByRole('button',{name:'Archivio'}).click();
  assert.doesNotMatch(await session.innerText(),/da ricalcolare/);
  await page.getByRole('button',{name:'Rimuovi Alfa fittizia'}).click();
  await page.getByRole('button',{name:'Annulla',exact:true}).click();
  assert.equal(await page.getByRole('button',{name:'Rimuovi Alfa fittizia'}).count(),1);
  await page.getByRole('button',{name:'Rimuovi Alfa fittizia'}).click();
  await page.getByRole('button',{name:'Conferma rimozione'}).click();
  assert.equal(await page.getByRole('button',{name:'Rimuovi Alfa fittizia'}).count(),0);
  assert.equal(await page.locator('.session-row').count(),19);
  const requests=await page.evaluate(()=>({archive:globalThis.archiveRequests||[],charts:globalThis.chartRequests||[],storage:JSON.stringify({...localStorage,...sessionStorage})}));
  assert.equal(requests.archive.includes('save'),false,'iOS temporary charts must not attempt native archive saves');
  assert.ok(requests.charts.some(request=>request.utcIso==='2000-01-01T12:00:00.000Z' && request.latMicro===41000000 && request.lngMicro===12000000));
  assert.doesNotMatch(requests.storage,/Alfa fittizia|Beta fittizia/,'temporary names must not be persisted by the UI');
  await page.reload({waitUntil:'domcontentloaded'});
  await page.locator('vs-chart-wheel canvas').waitFor({state:'visible',timeout:45000});
  await bottom.getByRole('button',{name:'Archivio'}).click();
  await page.getByText('Nessun tema temporaneo.').waitFor();
  assert.deepEqual(errors,[]);
  console.log('Synthetic iOS temporary chart creation, retry, synastry, removal confirmation and restart smoke passed.');
} finally {await browser.close();}
