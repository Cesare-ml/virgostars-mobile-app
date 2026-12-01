import type {AccountTransport} from './account-contract';

export type SyncConflict=Readonly<{chartId:string;kind:'update'|'delete'}>;
export type CreateIssueReason='create_archive_full'|'create_invalid_request'|'create_mutation_conflict'|'create_write_scope_required'|'create_rate_limited';
export type CreateIssue=Readonly<{chartId:string;reason:CreateIssueReason}>;
export type ReconcileReport=Readonly<{attempted:number;completed:number;completedIds:readonly string[];pending:number;blocked:number;createIssue:CreateIssue|null;
  conflicts:readonly SyncConflict[];moreConflicts:boolean;interrupted:boolean}>;
export type ReconcileResult=Readonly<{kind:'ready';report:ReconcileReport}>|
  Readonly<{kind:'authorization'|'unavailable'|'not_available'}>;
/** Local UI changes must never hide a different chart's pending conflict. */
export function updateConflictList(conflicts:readonly SyncConflict[],chartId:string,kind:SyncConflict['kind'],present:boolean):readonly SyncConflict[] {
  const remaining=conflicts.filter(item=>item.chartId!==chartId || (!present && item.kind!==kind));
  return present ? [...remaining,Object.freeze({chartId,kind})] : remaining;
}
const uuid=/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const count=(value:unknown,max:number):value is number=>typeof value==='number' && Number.isSafeInteger(value) && value>=0 && value<=max;
const reasons:readonly string[]=['create_archive_full','create_invalid_request','create_mutation_conflict','create_write_scope_required','create_rate_limited'];
export function isCreateIssueReason(value:string):value is CreateIssueReason {return reasons.includes(value);}

export async function requestAccountReconcile(transport:AccountTransport):Promise<ReconcileResult> {
  if(!transport.isNative()) return {kind:'not_available'};
  try {
    const raw=await transport.invoke('account_reconcile',{});
    if(!raw || typeof raw!=='object' || Array.isArray(raw)) return {kind:'unavailable'};
    const reply=raw as Record<string,unknown>;
    if(Object.keys(reply).sort().join(',')!=='report,status,version' || reply['version']!==1) return {kind:'unavailable'};
    if(['authorization','unavailable','not_available'].includes(String(reply['status'])) && reply['report']===null)
      return {kind:reply['status'] as 'authorization'|'unavailable'|'not_available'};
    if(reply['status']!=='ok' || !reply['report'] || typeof reply['report']!=='object' || Array.isArray(reply['report'])) return {kind:'unavailable'};
    const report=reply['report'] as Record<string,unknown>;
    if(Object.keys(report).sort().join(',')!=='attempted,blocked,completed,completedIds,conflicts,createIssue,interrupted,moreConflicts,pending' ||
      !count(report['attempted'],3) || !count(report['completed'],3) || report['completed']>report['attempted'] ||
      !Array.isArray(report['completedIds']) || report['completedIds'].length!==report['completed'] ||
      report['completedIds'].some((id:unknown)=>typeof id!=='string' || !uuid.test(id)) || new Set(report['completedIds']).size!==report['completedIds'].length ||
      !count(report['pending'],5000) || !count(report['blocked'],5000) || !Array.isArray(report['conflicts']) || report['conflicts'].length>100 ||
      typeof report['moreConflicts']!=='boolean' || typeof report['interrupted']!=='boolean') return {kind:'unavailable'};
    let createIssue:CreateIssue|null=null;
    if(report['createIssue']!==null) {
      const issue=report['createIssue'];
      if(!issue || typeof issue!=='object' || Array.isArray(issue)) return {kind:'unavailable'};
      const entry=issue as Record<string,unknown>;
      if(Object.keys(entry).sort().join(',')!=='chartId,reason' || typeof entry['chartId']!=='string' || !uuid.test(entry['chartId']) ||
        report['completedIds'].includes(entry['chartId']) || typeof entry['reason']!=='string' || !reasons.includes(entry['reason']) || !report['interrupted'] ||
        report['attempted']<=report['completed'] || report['pending']<1) return {kind:'unavailable'};
      createIssue=Object.freeze({chartId:entry['chartId'],reason:entry['reason'] as CreateIssueReason});
    }
    const conflicts:SyncConflict[]=[];const ids=new Set<string>();
    for(const entry of report['conflicts']) {
      if(!entry || typeof entry!=='object' || Array.isArray(entry)) return {kind:'unavailable'};
      const item=entry as Record<string,unknown>;
      if(Object.keys(item).sort().join(',')!=='chartId,kind' || typeof item['chartId']!=='string' || !uuid.test(item['chartId']) || ids.has(item['chartId']) ||
        (item['kind']!=='update' && item['kind']!=='delete')) return {kind:'unavailable'};
      ids.add(item['chartId']);conflicts.push(Object.freeze({chartId:item['chartId'],kind:item['kind']}));
    }
    return {kind:'ready',report:Object.freeze({attempted:report['attempted'],completed:report['completed'],completedIds:Object.freeze([...report['completedIds']]),pending:report['pending'],blocked:report['blocked'],createIssue,
      conflicts:Object.freeze(conflicts),moreConflicts:report['moreConflicts'],interrupted:report['interrupted']})};
  } catch {return {kind:'unavailable'};}
}
