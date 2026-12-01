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
        return {protocolVersion:1,status:'ok',ui:section==='ui'?value:null,chart:section==='chart'?value:null,stars:section==='stars'?value:null};
      }
      if(command==='calculate_fixed_stars') return {protocolVersion:1,status:'ok',catalog:'catalog',unavailableCount:0,stars:Array.from({length:10},(_,i)=>({id:i+1,name:'Synthetic star '+i,longitudeDeg:i*31,latitudeDeg:0,magnitude:1,approximate:false,constellation:null,trueAltitudeDeg:25,azimuthSouthWestDeg:80,interpretations:Object.fromEntries(['Sun','Moon','Mercury','Venus','Mars','Jupiter','Saturn','Uranus','Neptune','Pluto'].map(name=>[name,'Fictional Desktop interpretation']))}))};
      if(command==='calculate_chart') {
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
  const page=await browser.newPage({viewport:{width:390,height:844},hasTouch:true});await setup(page);
  await page.goto('http://localhost/',{waitUntil:'domcontentloaded'});
  const canvas=page.locator('vs-chart-wheel canvas');await canvas.waitFor({state:'visible',timeout:45000});
  const star=page.getByRole('button',{name:'Fixed stars',exact:true});await star.click();
  await page.waitForFunction(()=>document.querySelector('.star-tool')?.getAttribute('aria-pressed')==='true');
  const asset=await readFile(path.join(root,'assets/img/risuonatore-solare-vetro-satinato.png'));
  assert.ok(asset.length>200000,'Desktop resonator must be packaged');
  await page.waitForTimeout(1500);
  await canvas.scrollIntoViewIfNeeded();const box=await canvas.boundingBox();
  let hit=null;
  for(let y=10;y<box.height-10 && !hit;y+=6) for(let x=10;x<box.width-10 && !hit;x+=6) {
    await page.mouse.move(box.x+x,box.y+y);
    if(await page.locator('.selected-star').count())hit={x,y};
  }
  assert.ok(hit,'A visible star marker must be selectable');
  await page.getByRole('button',{name:'Close star details'}).click();
  await canvas.scrollIntoViewIfNeeded();const newBox=await canvas.boundingBox();
  let touchHit=false;
  for(let dy=-9;dy<=9 && !touchHit;dy+=2) for(let dx=-9;dx<=9 && !touchHit;dx+=2) {
    await canvas.evaluate((el,p)=>{const event={pointerType:'touch',pointerId:7,clientX:p.x,clientY:p.y,bubbles:true};el.dispatchEvent(new PointerEvent('pointerdown',event));el.dispatchEvent(new PointerEvent('pointerup',event));},{x:newBox.x+hit.x+dx,y:newBox.y+hit.y+dy});
    touchHit=await page.locator('.selected-star').count()>0;
  }
  assert.ok(touchHit,'A star marker must respond to touch');
  assert.match(await page.locator('.selected-star').innerText(),/Synthetic star/);
  const detailsBox=await page.locator('.selected-star').boundingBox();
  assert.ok(detailsBox && detailsBox.y>=0 && detailsBox.y+detailsBox.height<=844,'selected star details must remain within the phone viewport');
  assert.match(await page.locator('.star-interpretation').first().innerText(),/Fictional Desktop interpretation/);
  await page.getByRole('button',{name:'Close star details'}).click();
  await canvas.scrollIntoViewIfNeeded();const dragBox=await canvas.boundingBox();
  await canvas.evaluate((el,p)=>{
    el.dispatchEvent(new PointerEvent('pointerdown',{pointerType:'touch',pointerId:8,clientX:p.x,clientY:p.y,bubbles:true}));
    el.dispatchEvent(new PointerEvent('pointerup',{pointerType:'touch',pointerId:8,clientX:p.x+30,clientY:p.y,bubbles:true}));
  },{x:dragBox.x+hit.x,y:dragBox.y+hit.y});
  assert.equal(await page.locator('.selected-star').count(),0,'scrolling must not select a star');
  await page.locator('.fixed-stars > details > summary').click();
  const orb=page.locator('.fixed-stars input[type=range]').nth(1);
  await orb.evaluate(el=>{el.value='2.5';el.dispatchEvent(new Event('input',{bubbles:true}));});
  await page.getByRole('button',{name:'Save settings as defaults'}).click();
  assert.equal((await page.evaluate(()=>JSON.parse(localStorage.getItem('fixture-native-stars')))).longitudeOrb,2.5);
  await page.reload({waitUntil:'domcontentloaded'});
  await page.locator('vs-chart-wheel canvas').waitFor({state:'visible',timeout:45000});
  await page.getByRole('button',{name:'Fixed stars',exact:true}).click();
  await page.locator('.fixed-stars > details > summary').click();
  await page.waitForFunction(()=>document.querySelectorAll('.fixed-stars input[type=range]')[1]?.value==='2.5');
  console.log('Fixed-star wheel smoke passed: bundled resonator, markers and touch selection.');
} finally {await browser.close();}
