import type {ChartRecordV1} from './chart-archive-contract';
import type {AccountTransport} from './account-contract';
import type {AccountChartCreate} from '../astro/account-chart-create';

export type RemoteConflictChart=Readonly<{id:string;name:string;localDate:string;localTime:string|null;timeZone:string|null;
  placeMode:'manual'|'city'|'unknown';placeName:string;latitude:number|null;longitude:number|null;revision:number}>;
export type ConflictView=Readonly<{chartId:string;draft:ChartRecordV1;remote:RemoteConflictChart|null;reviewToken:string}>;
export type ConflictViewResult=Readonly<{kind:'ready';view:ConflictView}>|Readonly<{kind:'authorization'|'not_conflict'|'not_available'|'unavailable'}>;
export type AcceptRemoteStatus='accepted'|'authorization'|'not_conflict'|'review_changed'|'remote_missing'|'unsupported'|'network'|'sync_unconfirmed'|'invalid_request'|'not_available'|'unavailable';
export type MergeConflictStatus=Exclude<AcceptRemoteStatus,'accepted'>|'queued';
export type KeepMissingStatus='kept'|'authorization'|'review_changed'|'sync_conflict'|'sync_unconfirmed'|'invalid_request'|'not_available'|'unavailable';
export type MergeConflictRequest=Readonly<{chartId:string;reviewToken:string;chart:ChartRecordV1;payload:AccountChartCreate}>;
const uuid=/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const text=(v:unknown,max:number):v is string=>typeof v==='string' && v.length<=max && !/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/u.test(v);
export async function requestKeepMissing(transport:AccountTransport,chartId:string,remoteId:string):Promise<KeepMissingStatus> {
  if(!transport.isNative()) return 'not_available';
  if(!uuid.test(chartId) || !uuid.test(remoteId)) return 'invalid_request';
  try {
    const raw=await transport.invoke('account_keep_missing',{chartId,remoteId});
    if(!raw || typeof raw!=='object' || Array.isArray(raw)) return 'sync_unconfirmed';
    const r=raw as Record<string,unknown>, statuses=['kept','authorization','review_changed','sync_conflict','sync_unconfirmed','invalid_request','not_available','unavailable'];
    return Object.keys(r).sort().join(',')==='status,version' && r['version']===1 && typeof r['status']==='string' && statuses.includes(r['status'])
      ? r['status'] as KeepMissingStatus : 'sync_unconfirmed';
  } catch {return 'sync_unconfirmed';}
}
function parseRemote(value:unknown):RemoteConflictChart|null {
  if(!value || typeof value!=='object' || Array.isArray(value)) return null;
  const r=value as Record<string,unknown>;
  if(Object.keys(r).sort().join(',')!=='id,latitude,localDate,localTime,longitude,name,placeMode,placeName,revision,timeZone' ||
    typeof r['id']!=='string' || !uuid.test(r['id']) || !text(r['name'],255) || !r['name'].trim() ||
    typeof r['localDate']!=='string' || !/^\d{4}-\d{2}-\d{2}$/.test(r['localDate']) ||
    !(r['localTime']===null || (typeof r['localTime']==='string' && /^\d{2}:\d{2}:\d{2}$/.test(r['localTime']))) ||
    !(r['timeZone']===null || (text(r['timeZone'],80) && !!r['timeZone'])) ||
    !['manual','city','unknown'].includes(String(r['placeMode'])) || !text(r['placeName'],160) ||
    !((r['latitude']===null && r['longitude']===null) || (typeof r['latitude']==='number' && Number.isSafeInteger(r['latitude']) && Math.abs(r['latitude'])<=90_000_000 &&
       typeof r['longitude']==='number' && Number.isSafeInteger(r['longitude']) && Math.abs(r['longitude'])<=180_000_000)) ||
    typeof r['revision']!=='number' || !Number.isSafeInteger(r['revision']) || r['revision']<1) return null;
  return Object.freeze({id:r['id'],name:r['name'],localDate:r['localDate'],localTime:r['localTime'] as string|null,timeZone:r['timeZone'] as string|null,
    placeMode:r['placeMode'] as RemoteConflictChart['placeMode'],placeName:r['placeName'],latitude:r['latitude'] as number|null,longitude:r['longitude'] as number|null,revision:r['revision']});
}
export async function requestConflictView(transport:AccountTransport,chartId:string,validChartRecord:(chart:ChartRecordV1)=>boolean):Promise<ConflictViewResult> {
  if(!transport.isNative()) return {kind:'not_available'};
  if(!uuid.test(chartId)) return {kind:'unavailable'};
  try {
    const raw=await transport.invoke('account_conflict_view',{chartId});
    if(!raw || typeof raw!=='object' || Array.isArray(raw)) return {kind:'unavailable'};
    const reply=raw as Record<string,unknown>;
    if(Object.keys(reply).sort().join(',')!=='status,version,view' || reply['version']!==1) return {kind:'unavailable'};
    if(['authorization','not_conflict','not_available','unavailable'].includes(String(reply['status'])) && reply['view']===null)
      return {kind:reply['status'] as 'authorization'|'not_conflict'|'not_available'|'unavailable'};
    if(reply['status']!=='ok' || !reply['view'] || typeof reply['view']!=='object' || Array.isArray(reply['view'])) return {kind:'unavailable'};
    const view=reply['view'] as Record<string,unknown>;
    if(Object.keys(view).sort().join(',')!=='chartId,draft,remote,reviewToken' || view['chartId']!==chartId ||
      !view['draft'] || typeof view['draft']!=='object' || Array.isArray(view['draft']) ||
      Object.keys(view['draft']).sort().join(',')!=='id,latMicro,lngMicro,name,placeName,timeZone,utcIso' ||
      !validChartRecord(view['draft'] as ChartRecordV1) || (view['draft'] as ChartRecordV1).id!==chartId ||
      typeof view['reviewToken']!=='string' || !/^[0-9a-f]{64}$/.test(view['reviewToken'])) return {kind:'unavailable'};
    const remote=view['remote']===null?null:parseRemote(view['remote']);
    if(view['remote']!==null && !remote) return {kind:'unavailable'};
    return {kind:'ready',view:Object.freeze({chartId,draft:Object.freeze({...view['draft'] as ChartRecordV1}),remote,reviewToken:view['reviewToken']})};
  } catch {return {kind:'unavailable'};}
}
export async function requestAcceptRemote(transport:AccountTransport,chartId:string,reviewToken:string):Promise<AcceptRemoteStatus> {
  if(!transport.isNative()) return 'not_available';
  if(!uuid.test(chartId) || !/^[0-9a-f]{64}$/.test(reviewToken)) return 'invalid_request';
  try {
    const raw=await transport.invoke('account_accept_remote',{chartId,reviewToken});
    if(!raw || typeof raw!=='object' || Array.isArray(raw)) return 'sync_unconfirmed';
    const r=raw as Record<string,unknown>;
    const statuses=['accepted','authorization','not_conflict','review_changed','remote_missing','unsupported','network','sync_unconfirmed','invalid_request','not_available','unavailable'];
    return Object.keys(r).sort().join(',')==='status,version' && r['version']===1 && typeof r['status']==='string' && statuses.includes(r['status'])
      ? r['status'] as AcceptRemoteStatus : 'sync_unconfirmed';
  } catch {return 'sync_unconfirmed';}
}
export async function requestMergeConflict(transport:AccountTransport,request:MergeConflictRequest):Promise<MergeConflictStatus> {
  if(!transport.isNative()) return 'not_available';
  if(!uuid.test(request.chartId) || request.chart.id!==request.chartId || !/^[0-9a-f]{64}$/.test(request.reviewToken)) return 'invalid_request';
  try {
    const raw=await transport.invoke('account_merge_conflict',{request});
    if(!raw || typeof raw!=='object' || Array.isArray(raw)) return 'sync_unconfirmed';
    const r=raw as Record<string,unknown>;
    const statuses=['queued','authorization','not_conflict','review_changed','remote_missing','unsupported','network','sync_unconfirmed','invalid_request','not_available','unavailable'];
    return Object.keys(r).sort().join(',')==='status,version' && r['version']===1 && typeof r['status']==='string' && statuses.includes(r['status'])
      ? r['status'] as MergeConflictStatus : 'sync_unconfirmed';
  } catch {return 'sync_unconfirmed';}
}
