import {calculateVirgoStarsStudioStarContacts} from 'astrological-functions/virgostars-star-contacts';
import type {FixedStar} from '../native/fixed-stars-contract';
import type {RenderHouseSystem, TemaRenderData} from './tema-render-data';

export type StarContact =
  | Readonly<{kind:'unavailable'}>
  | Readonly<{kind:'ready'; conjunctions:readonly string[]; axis:'AS'|'DS'|'MC'|'IC'|null}>;
export type StarChartContact =
  | Readonly<{kind:'unavailable'}>
  | Readonly<{kind:'ready'; conjunctions:readonly string[]; projectedConjunctions:readonly string[]; axis:'AS'|'DS'|'MC'|'IC'|null}>;

/** Only visible, actually computed natal points participate. */
export function visibleNatalLongitudes(data:TemaRenderData, visible:Readonly<Record<string,{shown:boolean}|undefined>>):Record<string,number> {
  const points:Record<string,number> = {};
  for (const [name, planet] of Object.entries(data.planets)) {
    if (visible[name]?.shown && Number.isFinite(planet.longitude)) points[name] = planet.longitude;
  }
  return points;
}

/** Desktop selection semantics: only visible, computed projections participate. */
export function visibleDodecatemoriaLongitudes(data:TemaRenderData,
  visible:Readonly<Record<string,{shown:boolean}|undefined>>, selected:string):Record<string,number> {
  const points:Record<string,number> = {};
  for (const [name, planet] of Object.entries(data.planets)) {
    const longitude=planet.dodecatemoria?.longitude;
    if (visible[name]?.shown && (selected==='tutti' || name===selected) &&
        typeof longitude==='number' && Number.isFinite(longitude) && longitude>=0 && longitude<360) points[name]=longitude;
  }
  return points;
}

/** Reuse Studio's strict-orb profile; missing horizon coordinates remain unavailable. */
export function fixedStarContact(star:FixedStar, points:Readonly<Record<string,number>>,
  house:Pick<RenderHouseSystem,'ascendant'|'ds'|'mc'|'ic'>|null,
  longitudeOrb:number, axisOrb:number):StarContact {
  if (star.trueAltitudeDeg === null || star.azimuthSouthWestDeg === null) return {kind:'unavailable'};
  const coordinates = {longitudeDeg:star.longitudeDeg, trueAltitudeDeg:star.trueAltitudeDeg,
    azimuthDeg:(star.azimuthSouthWestDeg + 180) % 360};
  const conjunctions = longitudeOrb > 0
    ? calculateVirgoStarsStudioStarContacts({...coordinates, points, orbDeg:longitudeOrb}).conjunctions : [];
  const axis = house && axisOrb > 0
    ? calculateVirgoStarsStudioStarContacts({...coordinates, points:{}, orbDeg:axisOrb}).axis : null;
  return {kind:'ready', conjunctions, axis};
}

/** Keep projected conjunctions distinct; never use them to calculate an axis. */
export function fixedStarChartContact(star:FixedStar, natal:Readonly<Record<string,number>>,
  projected:Readonly<Record<string,number>>, house:Pick<RenderHouseSystem,'ascendant'|'ds'|'mc'|'ic'>|null,
  longitudeOrb:number, axisOrb:number):StarChartContact {
  const original=fixedStarContact(star,natal,house,longitudeOrb,axisOrb);
  if (original.kind==='unavailable') return original;
  const projection=longitudeOrb>0 && Object.keys(projected).length
    ? fixedStarContact(star,projected,null,longitudeOrb,0) : null;
  return {...original,projectedConjunctions:projection?.kind==='ready' ? projection.conjunctions : []};
}
