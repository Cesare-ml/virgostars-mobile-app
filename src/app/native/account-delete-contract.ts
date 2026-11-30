import type {ChartRecordV1} from './chart-archive-contract';
import type {AccountChartCreate} from '../astro/account-chart-create';
import type {AccountTransport} from './account-contract';

export type AccountDeleteRequest=Readonly<{operation:'probe'}>|Readonly<{operation:'delete';chart:ChartRecordV1;baseline:AccountChartCreate}>|
  Readonly<{operation:'keep';chart_id:string}>;
export type AccountDeleteStatus='available'|'not_available'|'deleted'|'kept'|'authorization'|'sync_conflict'|'sync_unconfirmed'|
  'not_linked'|'network'|'invalid_request'|'archive_locked'|'archive_full'|'archive_corrupt'|'archive_newer'|'archive_unavailable'|'unavailable';
const statuses:readonly string[]=['available','not_available','deleted','kept','authorization','sync_conflict','sync_unconfirmed',
  'not_linked','network','invalid_request','archive_locked','archive_full','archive_corrupt','archive_newer','archive_unavailable','unavailable'];

export async function requestAccountDelete(transport:AccountTransport,request:AccountDeleteRequest):Promise<AccountDeleteStatus> {
  let invoked=false;
  try {
    if(!transport.isNative()) return 'not_available';
    invoked=true;
    const value=await transport.invoke('account_delete',{request});
    if(!value || typeof value!=='object' || Array.isArray(value)) return request.operation==='delete'?'sync_unconfirmed':'not_available';
    const raw=value as Record<string,unknown>;
    if(Object.keys(raw).sort().join(',')!=='status,version' || raw['version']!==1 || typeof raw['status']!=='string' || !statuses.includes(raw['status']))
      return request.operation==='delete'?'sync_unconfirmed':'not_available';
    const status=raw['status'] as AccountDeleteStatus;
    if(request.operation==='probe' && status!=='available' && status!=='not_available') return 'not_available';
    if(request.operation!=='probe' && status==='available') return request.operation==='delete'?'sync_unconfirmed':'unavailable';
    return status;
  } catch {return request.operation==='delete' && invoked?'sync_unconfirmed':'not_available';}
}
