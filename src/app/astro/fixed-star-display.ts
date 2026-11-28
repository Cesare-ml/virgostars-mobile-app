import {locateLongitudeInHouses, normalize360, zodiacSignIndex} from 'astrological-functions';
import type {FixedStar} from '../native/fixed-stars-contract';

/** Desktop convention: unknown magnitudes are never interpreted as zero. */
export function starWithinMagnitude(star:Pick<FixedStar,'magnitude'>,limit:number|null,includeUnknown:boolean):boolean {
  return star.magnitude===null ? includeUnknown : limit===null || star.magnitude<=limit;
}

/** Display facts derived only from a validated star and the active natal cusps. */
export function fixedStarDisplay(star:FixedStar,cusps:readonly number[]|undefined) {
  const signIndex=zodiacSignIndex(star.longitudeDeg);
  let house:number|null=null;
  if(cusps) {try {house=locateLongitudeInHouses(star.longitudeDeg,cusps).house;} catch { /* Missing or invalid cusps have no house. */ }}
  return {star,signIndex,degreeInSign:star.longitudeDeg-signIndex*30,house,
    azimuthNorthEastDeg:star.azimuthSouthWestDeg===null ? null : normalize360(star.azimuthSouthWestDeg+180)};
}
