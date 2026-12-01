import type {AccountTransport} from './account-contract';
import type {Place} from '../astro/place-search';

export type AccountFormDraft=Readonly<{sourceChartId:string;name:string;utc:string;timeZone:string;occurrence:''|'earlier'|'later';
  latitude:string;longitude:string;placeQuery:string;place:Place|null}>;
export type AccountFormDraftState=Readonly<{revision:number;draft:AccountFormDraft|null;binding:string}>;
export type AccountFormDraftResult=Readonly<{kind:'ready';state:AccountFormDraftState}>|
  Readonly<{kind:'authorization'|'locked'|'corrupt'|'conflict'|'invalid_request'|'unconfirmed'|'not_available'}>;
type Request=Readonly<{operation:'read'}>|Readonly<{operation:'commit';binding:string;expected:number;draft:AccountFormDraft|null}>;
const uuid=/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const unsafe=/[\p{Cc}\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff]/u;
const object=(value:unknown):value is Record<string,unknown>=>!!value && typeof value==='object' && !Array.isArray(value);
const bounded=(value:unknown,max:number):value is string=>typeof value==='string' && [...value].length<=max && !unsafe.test(value);
const keys=(value:Record<string,unknown>,expected:string)=>Object.keys(value).sort().join(',')===expected;
function parsePlace(value:unknown):Place|null {
  if(!object(value) || !keys(value,'country,countryName,id,latitude,longitude,name,population,region,zone') ||
    typeof value['id']!=='number' || !Number.isSafeInteger(value['id']) || value['id']<0 ||
    typeof value['population']!=='number' || !Number.isSafeInteger(value['population']) || value['population']<0 ||
    typeof value['latitude']!=='number' || !Number.isFinite(value['latitude']) || Math.abs(value['latitude'])>90 ||
    typeof value['longitude']!=='number' || !Number.isFinite(value['longitude']) || Math.abs(value['longitude'])>180 ||
    !bounded(value['name'],160) || !bounded(value['country'],16) || !bounded(value['countryName'],160) ||
    !bounded(value['region'],160) || !bounded(value['zone'],120)) return null;
  return Object.freeze({id:value['id'],name:value['name'],latitude:value['latitude'],longitude:value['longitude'],
    country:value['country'],countryName:value['countryName'],region:value['region'],zone:value['zone'],population:value['population']});
}
function parseDraft(value:unknown):AccountFormDraft|null {
  if(!object(value) || !keys(value,'latitude,longitude,name,occurrence,place,placeQuery,sourceChartId,timeZone,utc') ||
    typeof value['sourceChartId']!=='string' || !uuid.test(value['sourceChartId']) || !bounded(value['name'],80) ||
    !bounded(value['utc'],64) || !bounded(value['timeZone'],120) || typeof value['occurrence']!=='string' || !['','earlier','later'].includes(value['occurrence']) ||
    !bounded(value['latitude'],64) || !bounded(value['longitude'],64) || !bounded(value['placeQuery'],160)) return null;
  const place=value['place']===null?null:parsePlace(value['place']);
  if(value['place']!==null && !place) return null;
  return Object.freeze({sourceChartId:value['sourceChartId'],name:value['name'],utc:value['utc'],timeZone:value['timeZone'],
    occurrence:value['occurrence'] as AccountFormDraft['occurrence'],latitude:value['latitude'],longitude:value['longitude'],placeQuery:value['placeQuery'],place});
}
export async function requestAccountFormDraft(transport:AccountTransport,request:Request):Promise<AccountFormDraftResult> {
  if(!transport.isNative()) return {kind:'not_available'};
  try {
    const draft=request.operation==='commit' && request.draft!==null ? parseDraft(request.draft) : null;
    if(request.operation==='commit' && (!/^[0-9a-f]{64}$/.test(request.binding) || !Number.isSafeInteger(request.expected) || request.expected<0 || request.expected>=Number.MAX_SAFE_INTEGER || (request.draft!==null && !draft))) return {kind:'invalid_request'};
    const body=request.operation==='read' ? {operation:'read'} : {operation:'commit',binding:request.binding,expected:request.expected,draft};
    const raw=await transport.invoke('account_form_draft',{request:body});
    if(!object(raw) || !keys(raw,'state,status,version') || raw['version']!==1) return {kind:'unconfirmed'};
    const statuses=['authorization','locked','corrupt','conflict','invalid_request','unconfirmed','not_available'];
    if(typeof raw['status']==='string' && statuses.includes(raw['status']) && raw['state']===null) return {kind:raw['status'] as Exclude<AccountFormDraftResult,{kind:'ready'}>['kind']};
    if(raw['status']!=='ok' || !object(raw['state']) || !keys(raw['state'],'binding,draft,revision') ||
      typeof raw['state']['binding']!=='string' || !/^[0-9a-f]{64}$/.test(raw['state']['binding']) ||
      typeof raw['state']['revision']!=='number' || !Number.isSafeInteger(raw['state']['revision']) || raw['state']['revision']<0) return {kind:'unconfirmed'};
    const saved=raw['state']['draft']===null?null:parseDraft(raw['state']['draft']);
    if(raw['state']['draft']!==null && !saved) return {kind:'unconfirmed'};
    if((raw['state']['revision']===0 && saved!==null) || (request.operation==='commit' &&
      (raw['state']['binding']!==request.binding || raw['state']['revision']!==request.expected+1 || JSON.stringify(saved)!==JSON.stringify(draft)))) return {kind:'unconfirmed'};
    return {kind:'ready',state:Object.freeze({revision:raw['state']['revision'],draft:saved,binding:raw['state']['binding']})};
  } catch {return {kind:'unconfirmed'};}
}
