import {invoke,isTauri} from '@tauri-apps/api/core';
import {requestAccount,type AccountOperation,type AccountResult} from './account-contract';
import {requestAccountCreate,type AccountCreateRequest,type AccountCreateStatus} from './account-create-contract';
import {requestAccountDelete,type AccountDeleteRequest,type AccountDeleteStatus} from './account-delete-contract';
import {requestAccountUpdate,type AccountUpdateRequest,type AccountUpdateStatus} from './account-update-contract';
import {requestAccountReconcile,type ReconcileResult} from './account-reconcile-contract';
import {requestAccountInbound,type InboundResult} from './account-inbound-contract';

export function accountOperation(operation:AccountOperation):Promise<AccountResult> {
  return requestAccount({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},operation);
}

export function accountCreate(request:AccountCreateRequest|null):Promise<AccountCreateStatus> {
  return requestAccountCreate({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},request);
}
export function accountDelete(request:AccountDeleteRequest):Promise<AccountDeleteStatus> {
  return requestAccountDelete({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},request);
}
export function accountUpdate(request:AccountUpdateRequest):Promise<AccountUpdateStatus> {
  return requestAccountUpdate({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},request);
}
export function accountReconcile():Promise<ReconcileResult> {
  return requestAccountReconcile({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)});
}
export function accountApplySnapshot():Promise<InboundResult> {
  return requestAccountInbound({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)});
}
