import {locateLongitudeInHouses} from 'astrological-functions';
import type {HouseSystemId} from '../native/chart-calculation-contract';
import type {TemaRenderData} from './tema-render-data';

/** Match Studio: the usable systems are the intersection, in natal order. */
export function commonHouseSystems<T extends string>(natal:readonly T[],comparison:readonly T[]):T[] {
  const supported=new Set(comparison);
  return natal.filter(system=>supported.has(system));
}

/** Place only the visible, computed source points into the target chart's cusps. */
export function synastryHouseRows(source:TemaRenderData,target:TemaRenderData,house:HouseSystemId|null,
  visible:Readonly<Record<string,{shown:boolean}|undefined>>):readonly {name:string;house:number|null}[] {
  const cusps=house ? target.houses[house]?.house : undefined;
  if(!cusps) return [];
  return Object.entries(source.planets).flatMap(([name,body])=>{
    if(!visible[name]?.shown) return [];
    let placed:number|null=null;
    try {placed=locateLongitudeInHouses(body.longitude,cusps).house;} catch { /* Preserve an unavailable house. */ }
    return [{name,house:placed}];
  });
}
