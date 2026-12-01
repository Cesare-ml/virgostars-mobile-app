import type {AccountTransport} from './account-contract';

export type AccountImportIssue=Readonly<{remoteId:string;reason:'unsupported'|'changed'}>;
export type AccountImportReport=Readonly<{imported:readonly Readonly<{chartId:string;remoteId:string}>[];linked:readonly string[];
  issues:readonly AccountImportIssue[];more:boolean;interrupted:boolean;interruption:'retry'|'archive_full'|null}>;
export type AccountImportResult=Readonly<{kind:'ready';report:AccountImportReport}>|
  Readonly<{kind:'authorization'|'pending_creates'|'unavailable'|'not_available'}>;
const uuid=/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const object=(value:unknown):value is Record<string,unknown>=>!!value && typeof value==='object' && !Array.isArray(value);
export async function requestAccountImport(transport:AccountTransport,binding:string):Promise<AccountImportResult> {
  if(!transport.isNative()) return {kind:'not_available'};
  if(!/^[a-f0-9]{64}$/.test(binding)) return {kind:'authorization'};
  try {
    const raw=await transport.invoke('account_import_snapshot',{binding});
    if(!object(raw) || Object.keys(raw).sort().join(',')!=='report,status,version' || raw['version']!==1) return {kind:'unavailable'};
    if(['authorization','pending_creates','unavailable','not_available'].includes(String(raw['status'])) && raw['report']===null)
      return {kind:raw['status'] as 'authorization'|'pending_creates'|'unavailable'|'not_available'};
    if(raw['status']!=='ok' || !object(raw['report'])) return {kind:'unavailable'};
    const report=raw['report'];
    if(Object.keys(report).sort().join(',')!=='imported,interrupted,interruption,issues,linked,more' || !Array.isArray(report['imported']) ||
      !Array.isArray(report['linked']) || report['linked'].length>100 || !Array.isArray(report['issues']) || report['imported'].length+report['issues'].length>3 ||
      typeof report['more']!=='boolean' || typeof report['interrupted']!=='boolean' ||
      !(report['interruption']===null || report['interruption']==='retry' || report['interruption']==='archive_full') ||
      (report['interrupted']!==(report['interruption']!==null))) return {kind:'unavailable'};
    const ids=new Set<string>(),localIds=new Set<string>();const imported:{chartId:string;remoteId:string}[]=[];const linked:string[]=[];
    for(const id of report['linked']) {
      if(typeof id!=='string' || !uuid.test(id) || ids.has(id)) return {kind:'unavailable'};
      ids.add(id);linked.push(id);
    }
    for(const entry of report['imported']) {
      if(!object(entry) || Object.keys(entry).sort().join(',')!=='chartId,remoteId' ||
        typeof entry['chartId']!=='string' || !uuid.test(entry['chartId']) || localIds.has(entry['chartId']) ||
        typeof entry['remoteId']!=='string' || !uuid.test(entry['remoteId']) || ids.has(entry['remoteId'])) return {kind:'unavailable'};
      ids.add(entry['remoteId']);localIds.add(entry['chartId']);imported.push(Object.freeze({chartId:entry['chartId'],remoteId:entry['remoteId']}));
    }
    const issues:AccountImportIssue[]=[];
    for(const entry of report['issues']) {
      if(!object(entry) || Object.keys(entry).sort().join(',')!=='reason,remoteId' || typeof entry['remoteId']!=='string' ||
        !uuid.test(entry['remoteId']) || ids.has(entry['remoteId']) || (entry['reason']!=='unsupported' && entry['reason']!=='changed')) return {kind:'unavailable'};
      ids.add(entry['remoteId']);issues.push(Object.freeze({remoteId:entry['remoteId'],reason:entry['reason']}));
    }
    return {kind:'ready',report:Object.freeze({imported:Object.freeze(imported),linked:Object.freeze(linked),issues:Object.freeze(issues),more:report['more'],interrupted:report['interrupted'],interruption:report['interruption']})};
  } catch {return {kind:'unavailable'};}
}
