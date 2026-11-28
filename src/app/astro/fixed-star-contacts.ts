import {calculateVirgoStarsStudioStarContacts} from 'astrological-functions/virgostars-star-contacts';
import type {FixedStar} from '../native/fixed-stars-contract';
import type {RenderHouseSystem, TemaRenderData} from './tema-render-data';

export type StarContact =
  | Readonly<{kind:'unavailable'}>
  | Readonly<{kind:'ready'; conjunctions:readonly string[]; axis:'AS'|'DS'|'MC'|'IC'|null}>;

/** Only visible, actually computed natal points participate. */
export function visibleNatalLongitudes(data:TemaRenderData, visible:Readonly<Record<string,{shown:boolean}|undefined>>):Record<string,number> {
  const points:Record<string,number> = {};
  for (const [name, planet] of Object.entries(data.planets)) {
    if (visible[name]?.shown && Number.isFinite(planet.longitude)) points[name] = planet.longitude;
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
