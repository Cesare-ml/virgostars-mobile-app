import type {ChartRecordV1} from './chart-archive-contract';
import type {AccountChartCreate} from '../astro/account-chart-create';
import type {AccountTransport} from './account-contract';

export type AccountUpdateRequest=Readonly<{operation:'save';original:ChartRecordV1;baseline:AccountChartCreate;
  draft:Readonly<{chart:ChartRecordV1;payload:AccountChartCreate}>}>|
  Readonly<{operation:'retry'|'keep';chart_id:string}>;
export type AccountUpdateStatus='updated'|'kept'|'authorization'|'sync_conflict'|'update_conflict'|'sync_unconfirmed'|'not_linked'|'not_pending'|
  'network'|'invalid_request'|'archive_locked'|'archive_full'|'archive_corrupt'|'archive_newer'|'archive_unavailable'|'unavailable'|'not_available';
const statuses:readonly string[]=['updated','kept','authorization','sync_conflict','update_conflict','sync_unconfirmed','not_linked','not_pending',
  'network','invalid_request','archive_locked','archive_full','archive_corrupt','archive_newer','archive_unavailable','unavailable','not_available'];

export async function requestAccountUpdate(transport:AccountTransport,request:AccountUpdateRequest):Promise<AccountUpdateStatus> {
  let invoked=false;
  try {
    if(!transport.isNative()) return 'not_available';
    invoked=true;
    const value=await transport.invoke('account_update',{request});
    if(!value || typeof value!=='object' || Array.isArray(value)) return 'sync_unconfirmed';
    const raw=value as Record<string,unknown>;
    if(Object.keys(raw).sort().join(',')!=='status,version' || raw['version']!==1 || typeof raw['status']!=='string' || !statuses.includes(raw['status'])) return 'sync_unconfirmed';
    const status=raw['status'] as AccountUpdateStatus;
    if((status==='updated' && request.operation==='keep') || (status==='kept' && request.operation!=='keep')) return 'sync_unconfirmed';
    return status;
  } catch {return invoked?'sync_unconfirmed':'not_available';}
}
