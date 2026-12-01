import type {ChartRequestV1} from './chart-calculation-contract';

export type FixedStar = Readonly<{id:number;name:string;longitudeDeg:number;latitudeDeg:number;
  magnitude:number|null;approximate:boolean;constellation:string|null;trueAltitudeDeg:number|null;azimuthSouthWestDeg:number|null;
  interpretations?:Readonly<Record<string,string>>}>;
export type FixedStarsResult = Readonly<{kind:'ready';catalog:'catalog';unavailableCount:number;stars:readonly FixedStar[]}> |
  Readonly<{kind:'not_native'|'invalid_request'|'provider_unavailable'|'out_of_range'|'catalog_missing'|'catalog_invalid'|'unavailable'}>;
export interface FixedStarsTransport {
  isNative():boolean;
  invoke(command:'calculate_fixed_stars', args:{request:ChartRequestV1 & {protocolVersion:1}}):Promise<unknown>;
}

const validText=(v:unknown,max:number):v is string=>typeof v==='string' && v.length>0 && v.length<=max && !/[\x00-\x1f\x7f]/.test(v);
const obj=(v:unknown):v is Record<string,unknown>=>typeof v==='object' && v!==null && !Array.isArray(v);
export async function requestFixedStars(port:FixedStarsTransport,request:ChartRequestV1):Promise<FixedStarsResult> {
  if(!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{3})?Z$/.test(request.utcIso) ||
    !Number.isInteger(request.latMicro) || Math.abs(request.latMicro)>90_000_000 ||
    !Number.isInteger(request.lngMicro) || Math.abs(request.lngMicro)>180_000_000) return {kind:'invalid_request'};
  if(!port.isNative()) return {kind:'not_native'};
  try {
    const raw=await port.invoke('calculate_fixed_stars',{request:{protocolVersion:1,...request}});
    if(!obj(raw) || raw['protocolVersion']!==1 || !Array.isArray(raw['stars']) || raw['stars'].length>2048) return {kind:'unavailable'};
    const status=raw['status'];
    if(status!=='ok') return {kind:status==='provider_unavailable' || status==='out_of_range' || status==='catalog_missing' || status==='catalog_invalid' || status==='invalid_request' ? status : 'unavailable'};
    const catalog=raw['catalog'], missing=raw['unavailableCount'];
    if(catalog!=='catalog' || !Number.isSafeInteger(missing) || (missing as number)<0 ||
       (missing as number)+raw['stars'].length>2048) return {kind:'unavailable'};
    const seen=new Set<number>();const stars:FixedStar[]=[];let interpretationBytes=0;
    for(const item of raw['stars']) {
      const altitude=item && obj(item) ? item['trueAltitudeDeg'] ?? null : null;
      const azimuth=item && obj(item) ? item['azimuthSouthWestDeg'] ?? null : null;
      if(!obj(item) || !Number.isSafeInteger(item['id']) || (item['id'] as number)<1 || (item['id'] as number)>1_000_000 || seen.has(item['id'] as number) ||
        !validText(item['name'],80) || typeof item['longitudeDeg']!=='number' || !Number.isFinite(item['longitudeDeg']) || item['longitudeDeg']<0 || item['longitudeDeg']>=360 ||
        typeof item['latitudeDeg']!=='number' || !Number.isFinite(item['latitudeDeg']) || Math.abs(item['latitudeDeg'])>90 ||
        !(item['magnitude']===null || typeof item['magnitude']==='number' && Number.isFinite(item['magnitude']) && item['magnitude']>=-10 && item['magnitude']<=20) ||
        typeof item['approximate']!=='boolean' || !(item['constellation']===null || item['constellation']==='' || validText(item['constellation'],160)) ||
        !((altitude===null && azimuth===null) || (typeof altitude==='number' && Number.isFinite(altitude) && Math.abs(altitude)<=90 && typeof azimuth==='number' && Number.isFinite(azimuth) && azimuth>=0 && azimuth<360))) return {kind:'unavailable'};
      let interpretations:Readonly<Record<string,string>>|undefined;
      if(item['interpretations']!==undefined) {
        if(!obj(item['interpretations'])) return {kind:'unavailable'};
        const entries=Object.entries(item['interpretations']);
        if(entries.length>32 || entries.some(([key,value])=>!validText(key,80) || typeof value!=='string' || value.length>8192 || value.includes('\0'))) return {kind:'unavailable'};
        interpretationBytes+=entries.reduce((total,[key,value])=>total+key.length+(value as string).length,0);
        if(interpretationBytes>8*1024*1024) return {kind:'unavailable'};
        interpretations=Object.fromEntries(entries) as Record<string,string>;
      }
      seen.add(item['id'] as number);
      stars.push({id:item['id'] as number,name:item['name'],longitudeDeg:item['longitudeDeg'],latitudeDeg:item['latitudeDeg'],
        magnitude:item['magnitude'] as number|null,approximate:item['approximate'],constellation:item['constellation'] as string|null,
        trueAltitudeDeg:altitude as number|null,azimuthSouthWestDeg:azimuth as number|null,...(interpretations ? {interpretations} : {})});
    }
    return {kind:'ready',catalog,unavailableCount:missing as number,stars};
  } catch {return {kind:'unavailable'};}
}
