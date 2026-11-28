/** Recorded Studio events. A missing threshold is never extrapolated. */
export type SynodRecord=Readonly<{body:string;startMillis:number|null;phase:string|null;phaseStatus:string|null;phaseStartsMillis:readonly [number,number,number,number]|null}>;
export type SynodResult=Readonly<{kind:'ready';records:readonly SynodRecord[]}> | Readonly<{kind:'not_native'|'archive_missing'|'archive_invalid'|'invalid_request'|'unavailable'}>;
export type SynodTransport={isNative():boolean;invoke(command:'synod_events',args:{request:{protocolVersion:1;utcMillis:number}}):Promise<unknown>};
export const MIN_SYNOD_MS=-62_135_596_800_000, MAX_SYNOD_MS=32_535_216_000_000;

export async function requestSynods(port:SynodTransport,utcMillis:number):Promise<SynodResult> {
  if(!Number.isSafeInteger(utcMillis) || utcMillis<MIN_SYNOD_MS || utcMillis>=MAX_SYNOD_MS) return {kind:'invalid_request'};
  if(!port.isNative()) return {kind:'not_native'};
  try {
    const raw=await port.invoke('synod_events',{request:{protocolVersion:1,utcMillis}});
    if(!raw || typeof raw!=='object' || Array.isArray(raw)) return {kind:'unavailable'};
    const data=raw as Record<string,unknown>;
    if(data['protocolVersion']!==1 || !Array.isArray(data['records']) || data['records'].length>128) return {kind:'unavailable'};
    if(data['status']!=='ok') {
      const status=data['status'];
      return {kind:status==='archive_missing'||status==='archive_invalid'||status==='invalid_request' ? status : 'unavailable'};
    }
    const records:SynodRecord[]=[],seen=new Set<string>();
    for(const value of data['records']) {
      if(!value || typeof value!=='object' || Array.isArray(value)) return {kind:'unavailable'};
      const row=value as Record<string,unknown>,body=row['body'],start=row['startMillis'],phase=row['phase'],status=row['phaseStatus'],times=row['phaseStartsMillis'];
      if(typeof body!=='string' || body.length<1 || body.length>80 || /[\x00-\x1f\x7f]/.test(body) || seen.has(body) ||
        !(start===null || (Number.isSafeInteger(start) && (start as number)<=utcMillis && (start as number)>=MIN_SYNOD_MS)) ||
        !(phase===null || (typeof phase==='string' && /^[A-Z0-9]{1,16}$/.test(phase))) ||
        !(status===null || (typeof status==='string' && /^[a-z_]{1,80}$/.test(status)))) return {kind:'unavailable'};
      if(!(times===null || (Array.isArray(times) && times.length===4 && times.every((t,i)=>Number.isSafeInteger(t) && t>=MIN_SYNOD_MS && t<MAX_SYNOD_MS && (i===0 || t>times[i-1])) && times[0]===start))) return {kind:'unavailable'};
      seen.add(body);
      records.push({body,startMillis:start as number|null,phase:phase as string|null,phaseStatus:status as string|null,
        phaseStartsMillis:Array.isArray(times)?[times[0],times[1],times[2],times[3]]:null});
    }
    return {kind:'ready',records};
  } catch {return {kind:'unavailable'};}
}
