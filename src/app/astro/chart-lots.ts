import {locateLongitudeInHouses,zodiacSignIndex} from 'astrological-functions';
import {calculateVirgoStarsKleroi} from 'astrological-functions/virgostars-kleroi';
import {calculateRegoloArabicPartPositions} from 'astrological-functions/regolo-arabic-parts';
import type {TemaRenderData} from './tema-render-data';

export type LotRow=Readonly<{name:string;longitude:number;signIndex:number;degreeInSign:number;house:number|null;formula?:string}>;
export type ChartLots=Readonly<{sect:'DAY'|'NIGHT'; kleroi:readonly LotRow[];
  parts:Readonly<{essentials:readonly LotRow[];houses:readonly (readonly LotRow[])[]}>|null}>;

/** Studio's explicitly named tropical compatibility profile; no astronomy or time is inferred. */
export function chartLots(data:TemaRenderData|null,houseId:string|null,birthTimeKnown:boolean):ChartLots|null {
  const house=houseId && data?.houses[houseId];
  const sun=data?.planets['Sun']?.longitude, moon=data?.planets['Moon']?.longitude;
  if (!birthTimeKnown || !data || !house || sun===undefined || moon===undefined) return null;
  try {
    const planets:Record<string,number>={};
    for(const [name,planet] of Object.entries(data.planets)) planets[name]=planet.longitude;
    const result=calculateVirgoStarsKleroi({profile:'VIRGOSTARS_LEGACY_V1',birthTimeKnown:true,
      zodiac:'TROPICAL',ascendantDeg:house.ascendant,planets:{...planets,Sun:sun,Moon:moon}});
    const row=(name:string,longitude:number,formula?:string):LotRow=>{
      const signIndex=zodiacSignIndex(longitude);
      let position:number|null=null;
      try {position=locateLongitudeInHouses(longitude,house.house).house;} catch { /* Missing house stays unavailable. */ }
      return {name,longitude,signIndex,degreeInSign:longitude-signIndex*30,house:position,...(formula ? {formula} : {})};
    };
    const kleroi=Object.entries(result.lots).map(([name,longitude])=>row(name,longitude));
    let parts:ChartLots['parts']=null;
    try {
      // The mobile chart contract does not supply a preceding new moon.
      const calculated=calculateRegoloArabicPartPositions({ascendantDeg:house.ascendant,mcDeg:house.mc,
        cuspsDeg:house.house,planets:{...planets,...result.lots},sect:result.sect});
      const map=(item:typeof calculated.essenziali[number])=>row(item.nome,item.longitude,item.descrizione);
      parts={essentials:calculated.essenziali.map(map),houses:calculated.abumashar.map(group=>group.map(map))};
    } catch { /* Kleroi remain usable if a required planetary input is unavailable. */ }
    return {sect:result.sect,kleroi,parts};
  } catch { return null; }
}
