import type {AccountTransport} from './account-contract';

export type InboundConflict=Readonly<{chartId:string;remoteId:string;reason:'missing'|'unsupported'|'changed'}>;
export type InboundResult=Readonly<{kind:'ready';report:Readonly<{updated:number;updatedIds:readonly string[];blocked:number;protected:number;verified:readonly string[];
  unresolved:readonly InboundConflict[];unresolvedTruncated:boolean;more:boolean;interrupted:boolean}>}>|
  Readonly<{kind:'authorization'|'unavailable'|'not_available'}>;
const uuid=/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const count=(v:unknown,max:number):v is number=>typeof v==='number' && Number.isSafeInteger(v) && v>=0 && v<=max;

export async function requestAccountInbound(transport:AccountTransport,protectedChartId:string|null):Promise<InboundResult> {
  if(!transport.isNative()) return {kind:'not_available'};
  if(protectedChartId!==null && !uuid.test(protectedChartId)) return {kind:'unavailable'};
  try {
    const raw=await transport.invoke('account_apply_snapshot',{protectedChartId});
    if(!raw || typeof raw!=='object' || Array.isArray(raw)) return {kind:'unavailable'};
    const r=raw as Record<string,unknown>;
    if(Object.keys(r).sort().join(',')!=='report,status,version' || r['version']!==1) return {kind:'unavailable'};
    if(['authorization','unavailable','not_available'].includes(String(r['status'])) && r['report']===null)
      return {kind:r['status'] as 'authorization'|'unavailable'|'not_available'};
    if(r['status']!=='ok' || !r['report'] || typeof r['report']!=='object' || Array.isArray(r['report'])) return {kind:'unavailable'};
    const report=r['report'] as Record<string,unknown>;
    if(Object.keys(report).sort().join(',')!=='blocked,interrupted,more,protected,unresolved,unresolvedTruncated,updated,updatedIds,verified' ||
      !count(report['updated'],3) || !count(report['blocked'],5000) || !count(report['protected'],1) || !Array.isArray(report['verified']) || report['verified'].length>3 ||
      !Array.isArray(report['updatedIds']) || report['updatedIds'].length!==report['updated'] ||
      !Array.isArray(report['unresolved']) || report['unresolved'].length>100 ||
      typeof report['unresolvedTruncated']!=='boolean' || typeof report['more']!=='boolean' || typeof report['interrupted']!=='boolean') return {kind:'unavailable'};
    const ids=new Set<string>(),verified:string[]=[];
    for(const id of report['verified']) {if(typeof id!=='string' || !uuid.test(id) || ids.has(id)) return {kind:'unavailable'};ids.add(id);verified.push(id);}
    if(report['updated']>verified.length) return {kind:'unavailable'};
    const updatedIds:string[]=[];const updatedSet=new Set<string>();
    for(const id of report['updatedIds']) {if(typeof id!=='string' || !ids.has(id) || updatedSet.has(id)) return {kind:'unavailable'};updatedSet.add(id);updatedIds.push(id);}
    const unresolved:InboundConflict[]=[];
    for(const rawItem of report['unresolved']) {
      if(!rawItem || typeof rawItem!=='object' || Array.isArray(rawItem)) return {kind:'unavailable'};
      const item=rawItem as Record<string,unknown>;
      if(Object.keys(item).sort().join(',')!=='chartId,reason,remoteId' || typeof item['chartId']!=='string' || !uuid.test(item['chartId']) || ids.has(item['chartId']) ||
        typeof item['remoteId']!=='string' || !uuid.test(item['remoteId']) || !['missing','unsupported','changed'].includes(String(item['reason']))) return {kind:'unavailable'};
      ids.add(item['chartId']);unresolved.push(Object.freeze({chartId:item['chartId'],remoteId:item['remoteId'],reason:item['reason'] as InboundConflict['reason']}));
    }
    return {kind:'ready',report:Object.freeze({updated:report['updated'],updatedIds:Object.freeze(updatedIds),blocked:report['blocked'],protected:report['protected'],verified:Object.freeze(verified),unresolved:Object.freeze(unresolved),
      unresolvedTruncated:report['unresolvedTruncated'],more:report['more'],interrupted:report['interrupted']})};
  } catch {return {kind:'unavailable'};}
}
