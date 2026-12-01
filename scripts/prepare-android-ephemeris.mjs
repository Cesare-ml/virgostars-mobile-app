// Stage the same local data used by Desktop. Datasets stay outside Git.
import {createHash} from 'node:crypto';
import {createReadStream} from 'node:fs';
import {access, copyFile, link, mkdir, stat} from 'node:fs/promises';
import {constants} from 'node:fs';
import {dirname, join, resolve} from 'node:path';

const desktop=resolve(process.env.VIRGOSTARS_DESKTOP_DATA_ROOT || '../virgostars-desktop/.local');
const output=resolve('.local/ephemeris');
const files=[
  ['ephemeris/de441-slice.eph','de441-slice.eph',111662384,'72ee04b5ee048320ae3198f9f70d02e03aef2229260ade0bc2404efe7a744f32'],
  ['ephemeris/chiron.bsp','chiron.bsp',3694592,'3bf6d28397afd4fdda6634cfc3d0601cdf0ff7a945f08028b4a440820cf73ace'],
  ['ephemeris/fixed-stars.json','fixed-stars.json',262286,'881ce958493da40453ccba9718394b225c1007f2ac10aed834a416f65b6a87b9'],
  ['ephemeris/usno/deltat.data','usno/deltat.data',13545,'7396fcfdad33856b5242f288887678d75f3803494fa79394bc02f37eb99efc1e'],
  ['ephemeris/usno/historic_deltat.data','usno/historic_deltat.data',30345,'9f43514119060601a00624a5d9287a91b0b1f5e12bec5209bbabda90b392b70b'],
  ['ephemeris/usno/deltat.preds','usno/deltat.preds',1483,'5d864fddd30b2c64d2a86d3debbb25604eb5de44370c96bccf2abd5463f3db08'],
  ['event-ephemeris/virgostars-events-20261110.vseph-p0','events.vseph-p0',4143385,'c7746927f9132aea8fc338524d4bc6927010229e1589ff6f1bff5e4f8f6d8c2e'],
];
async function matches(path,bytes,digest) {
  try {
    if((await stat(path)).size!==bytes) return false;
    const hash=createHash('sha256');
    for await(const chunk of createReadStream(path)) hash.update(chunk);
    return hash.digest('hex')===digest;
  } catch {return false;}
}
for(const [sourceName,targetName,bytes,digest] of files) {
  const source=join(desktop,sourceName), target=join(output,targetName);
  if(!await matches(source,bytes,digest)) throw Error(`Missing or incompatible Desktop data: ${sourceName}`);
  await mkdir(dirname(target),{recursive:true});
  let present=true;try {await access(target);} catch {present=false;}
  if(!present) {
    try {await link(source,target);} catch(error) {
      if(error.code==='EEXIST') throw error;
      await copyFile(source,target,constants.COPYFILE_EXCL);
    }
  }
  if(!await matches(target,bytes,digest)) throw Error(`Existing staged data differs: ${targetName}`);
}
console.log('Android ephemeris data staged from Desktop.');
