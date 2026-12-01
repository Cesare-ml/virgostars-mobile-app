import {chromium} from '../../astrological-charts/node_modules/playwright-core/index.mjs';
import {readFile} from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';

// Synthetic IPC and visibly fictional settings only; no device key or personal record.
const root=path.resolve('dist/virgostars-mobile/browser');
const browser=await chromium.launch({executablePath:process.env.CHROME_PATH || 'C:/Program Files/Google/Chrome/Application/chrome.exe',headless:true,args:['--use-angle=swiftshader','--enable-unsafe-swiftshader']});
async function setup(page,legacyVersion=1) {
  await page.route('**/*',async route=>{
    const url=new URL(route.request().url());if(url.hostname!=='localhost')return route.abort();
    const file=path.resolve(root,url.pathname==='/'?'index.html':decodeURIComponent(url.pathname.slice(1)));
    if(!file.startsWith(root+path.sep))return route.abort();
    try {await route.fulfill({status:200,contentType:({'.html':'text/html','.js':'text/javascript','.css':'text/css','.png':'image/png','.json':'application/json'})[path.extname(file)]??'application/octet-stream',body:await readFile(file)});}catch{await route.fulfill({status:404,body:''});}
  });
  await page.addInitScript(version=>{
    if(!localStorage.getItem('fixture-seeded')) {
      localStorage.setItem('fixture-seeded','yes');
      localStorage.setItem('virgostars.mobile.ui-preferences.v1',JSON.stringify({version,theme:'light',locale:'en'}));
      localStorage.setItem('virgostars.mobile.chart-settings.v1',JSON.stringify({version,settings:{showAspects:false,aspects:{quinconce:{active:true,orb:1.5}},points:{Uranus:{shown:false,orb:4,aspects:true}}}}));
    }
    globalThis.isTauri=true;
    globalThis.__TAURI_INTERNALS__={invoke:async(command,args)=>{
      if(command==='runtime_info')return {schema_version:1,platform:'synthetic',mode:'prototype'};
      if(command==='startup_preference')return {protocolVersion:1,status:'ok',preference:{mode:'sky',chartId:null}};
      if(command==='device_preferences') {
        const {section,operation}=args.request,key='fixture-native-'+section;
        if(operation==='set') {
          if(globalThis.delayNextUi && section==='ui'){globalThis.delayNextUi=false;await new Promise(resolve=>globalThis.releaseDelayedUi=resolve);}
          if(globalThis.failNextUi && section==='ui'){globalThis.failNextUi=false;return {protocolVersion:1,status:'unavailable',ui:null,chart:null};}
          localStorage.setItem(key,JSON.stringify(args.request[section]));
          if(section==='ui')globalThis.fixtureUiWrites=(globalThis.fixtureUiWrites||0)+1;
        }
        const value=JSON.parse(localStorage.getItem(key)||'null');
        return {protocolVersion:1,status:'ok',ui:section==='ui'?value:null,chart:section==='chart'?value:null};
      }
      if(command==='calculate_chart') {
        globalThis.fixtureChartCalls=(globalThis.fixtureChartCalls||0)+1;
        if(globalThis.fixtureHoldFirstChart && globalThis.fixtureChartCalls===1) await new Promise(resolve=>globalThis.releaseFirstChart=resolve);
        const ids=['Sun','Moon','Mercury','Venus','Mars','Jupiter','Saturn','Uranus','Neptune','Pluto'];
        const house=id=>({id,cuspsDeg:Array.from({length:12},(_,i)=>(100+i*30)%360),ascendantDeg:100,mcDeg:10,armcDeg:10,vertexDeg:200});
        return {protocolVersion:1,status:'ok',provider:{id:'fixture',engineVersion:'test'},chart:{julianDayUt:2451545,
          bodies:ids.map((id,i)=>({id,longitudeDeg:i*31%360,latitudeDeg:i+0.1,distanceAu:1,longitudeSpeed:1,latitudeSpeed:0,distanceSpeed:0,rightAscensionDeg:i*31%360,declinationDeg:i,ephemerisSource:'moshier'})),
          houses:[house('egizia'),house('koch')],unavailableBodies:[],unavailableHouseSystems:[]}};
      }
      if(command==='chart_archive')return {protocolVersion:1,status:'ok',charts:[],legacyPresent:false};
      throw Error('unsupported fixture command');
    }};
  },legacyVersion);
}

try {
  const page=await browser.newPage({viewport:{width:390,height:844}});await setup(page);
  await page.goto('http://localhost/',{waitUntil:'domcontentloaded'});
  await page.locator('vs-chart-wheel').waitFor({timeout:45000});
  const nav=page.getByRole('navigation',{name:'Chart sections'});
  await nav.getByRole('button',{name:'Elements',exact:true}).click();
  await page.getByRole('heading',{name:'Elements',exact:true}).waitFor();
  assert.equal(await page.getByRole('button',{name:'Show dodecatemoria',exact:true}).count(),0);
  await nav.getByRole('button',{name:'Dodecatemoria',exact:true}).click();
  await page.getByRole('heading',{name:'Dodecatemoria',exact:true}).waitFor();
  await page.goBack();await page.getByRole('heading',{name:'Elements',exact:true}).waitFor();
  await nav.getByRole('button',{name:'Lots',exact:true}).click();
  await page.getByRole('heading',{name:'Kleroi and Arabic parts'}).waitFor();
  await nav.getByRole('button',{name:'Tools',exact:true}).click();
  assert.equal(await page.locator('input[type=file]').count(),0);
  assert.equal(await page.getByText('Location and election').count(),0);
  await page.getByRole('button',{name:'Settings',exact:true}).click();
  assert.equal(await page.getByRole('button',{name:'Chiron ephemeris'}).count(),0);
  await page.getByRole('button',{name:'Appearance',exact:true}).click();
  await page.getByRole('heading',{name:'Appearance',exact:true}).waitFor();
  await page.goBack();await page.getByRole('button',{name:'Appearance',exact:true}).waitFor();
  await page.getByRole('button',{name:'Library',exact:true}).click();
  await page.getByRole('button',{name:'New chart',exact:true}).first().click();
  await page.getByLabel('IANA time zone (e.g. Europe/Rome)').waitFor();
  await page.goBack();await page.getByRole('heading',{name:'My library'}).waitFor();
  const delayed=await browser.newPage({viewport:{width:390,height:844}});
  await delayed.addInitScript(()=>{globalThis.fixtureHoldFirstChart=true;});await setup(delayed);
  await delayed.goto('http://localhost/',{waitUntil:'domcontentloaded'});
  await delayed.waitForFunction(()=>typeof globalThis.releaseFirstChart==='function');
  await delayed.getByRole('navigation',{name:'Navigation'}).getByRole('button',{name:'Chart',exact:true}).click();
  await delayed.evaluate(()=>globalThis.releaseFirstChart());
  await delayed.locator('vs-chart-wheel').waitFor({timeout:45000});
  await delayed.close();
  const returned=await browser.newPage({viewport:{width:390,height:844}});
  await returned.addInitScript(()=>{globalThis.fixtureHoldFirstChart=true;});await setup(returned);
  await returned.goto('http://localhost/',{waitUntil:'domcontentloaded'});
  await returned.waitForFunction(()=>typeof globalThis.releaseFirstChart==='function');
  const bottom=returned.getByRole('navigation',{name:'Navigation'});
  await bottom.getByRole('button',{name:'Library',exact:true}).click();
  await bottom.getByRole('button',{name:'Chart',exact:true}).click();
  await returned.locator('vs-chart-wheel').waitFor({timeout:45000});
  assert.equal(await returned.evaluate(()=>globalThis.fixtureChartCalls),2);
  await returned.evaluate(()=>globalThis.releaseFirstChart());
  await returned.locator('vs-chart-wheel canvas').waitFor({state:'visible',timeout:45000});
  await returned.close();
  console.log('Navigation smoke passed: chart panels, Android-style back, settings and safe form exit.');
} finally {await browser.close();}
