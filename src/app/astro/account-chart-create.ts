import type {ChartRecordV1} from '../native/chart-archive-contract';
import type {CivilTime, CivilTimeResult} from './civil-time';

/** Candidate wire shape for the independently consented server create operation. */
export type AccountChartCreate = Readonly<{
  mutationId:string; name:string; localDate:string; localTime:string; timeUnknown:false;
  utcIso:string; timeZone:string; latMicro:number; lngMicro:number; placeName:string; groups:readonly string[];
}>;

type Dependencies = Readonly<{
  validChartRecord:(chart:ChartRecordV1)=>boolean;
  instantToCivilExact:(epoch:number, zone:string)=>CivilTime|null;
  civilTimeToUtc:(civil:string, zone:string)=>CivilTimeResult;
}>;
export type CreatePlan =
  | Readonly<{kind:'ready'; payload:AccountChartCreate}>
  | Readonly<{kind:'invalid'|'place_too_long'|'subsecond'|'unknown_zone'|'ambiguous'|'zone_mismatch'}>;

const UUID=/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

/**
 * Prepare only representable input; this does not grant access, enqueue or send.
 * The caller must retain the same mutation ID and exact payload across retries.
 */
export function planAccountChartCreate(chart:ChartRecordV1, mutationId:string, deps:Dependencies):CreatePlan {
  if (!UUID.test(mutationId) || !deps.validChartRecord(chart) || !chart.name) return {kind:'invalid'};
  if ([...chart.placeName].length > 100) return {kind:'place_too_long'};
  const epoch=Date.parse(chart.utcIso);
  if (epoch % 1000 !== 0) return {kind:'subsecond'};
  const local=deps.instantToCivilExact(epoch,chart.timeZone);
  if (!local) return {kind:'unknown_zone'};
  if (local.occurrence) return {kind:'ambiguous'};
  const resolved=deps.civilTimeToUtc(local.civil,chart.timeZone);
  if (resolved.kind !== 'ready' || Date.parse(resolved.utcIso) !== epoch) return {kind:'zone_mismatch'};
  const [localDate,shortTime]=local.civil.split('T');
  const localTime=shortTime.length===5 ? `${shortTime}:00` : shortTime;
  // The server uses the platform Intl time-zone database, which may differ
  // from the bundled database. Refuse an observable mismatch before queuing.
  try {
    const parts=Object.fromEntries(new Intl.DateTimeFormat('en-CA',{timeZone:chart.timeZone,calendar:'gregory',
      numberingSystem:'latn',year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',
      second:'2-digit',hourCycle:'h23'}).formatToParts(new Date(epoch)).filter(p=>p.type!=='literal').map(p=>[p.type,p.value]));
    if (`${parts.year}-${parts.month}-${parts.day}`!==localDate || `${parts.hour}:${parts.minute}:${parts.second}`!==localTime)
      return {kind:'zone_mismatch'};
  } catch {return {kind:'unknown_zone'};}
  return {kind:'ready',payload:Object.freeze({mutationId,name:chart.name,localDate,localTime,timeUnknown:false,
    utcIso:new Date(epoch).toISOString(),timeZone:chart.timeZone,latMicro:chart.latMicro,lngMicro:chart.lngMicro,
    placeName:chart.placeName,groups:Object.freeze([])})};
}
