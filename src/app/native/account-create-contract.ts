import type {ChartRecordV1} from './chart-archive-contract';
import type {AccountChartCreate} from '../astro/account-chart-create';
import type {AccountTransport} from './account-contract';

export type AccountCreateRequest=Readonly<{chart:ChartRecordV1;payload:AccountChartCreate}>;
export type AccountCreateStatus='available'|'not_available'|'created'|'authorization'|'sync_conflict'|'sync_unconfirmed'|
  'invalid_request'|'archive_locked'|'archive_full'|'archive_corrupt'|'archive_newer'|'archive_unavailable'|'unavailable'|
  'create_archive_full'|'create_invalid_request'|'create_mutation_conflict'|'create_write_scope_required'|'create_rate_limited';
const statuses:readonly string[]=['available','not_available','created','authorization','sync_conflict','sync_unconfirmed',
  'invalid_request','archive_locked','archive_full','archive_corrupt','archive_newer','archive_unavailable','unavailable',
  'create_archive_full','create_invalid_request','create_mutation_conflict','create_write_scope_required','create_rate_limited'];

/** An invalid or lost response after a write is always unconfirmed. */
export async function requestAccountCreate(transport:AccountTransport,request:AccountCreateRequest|null):Promise<AccountCreateStatus> {
  let invoked=false;
  try {
    if (!transport.isNative()) return 'not_available';
    invoked=true;
    const value=await transport.invoke('account_create',{request});
    if (!value || typeof value!=='object' || Array.isArray(value)) return request?'sync_unconfirmed':'not_available';
    const raw=value as Record<string,unknown>;
    if (Object.keys(raw).sort().join(',')!=='status,version' || raw['version']!==1 ||
      typeof raw['status']!=='string' || !statuses.includes(raw['status'])) return request?'sync_unconfirmed':'not_available';
    const status=raw['status'] as AccountCreateStatus;
    if (request && status==='available') return 'sync_unconfirmed';
    if (!request && status!=='available' && status!=='not_available') return 'not_available';
    return status;
  } catch { return request && invoked?'sync_unconfirmed':'not_available'; }
}
