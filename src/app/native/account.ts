import {invoke,isTauri} from '@tauri-apps/api/core';
import {requestAccount,type AccountOperation,type AccountResult} from './account-contract';
import {requestAccountCreate,type AccountCreateRequest,type AccountCreateStatus} from './account-create-contract';
import {requestAccountDelete,type AccountDeleteRequest,type AccountDeleteStatus} from './account-delete-contract';

export function accountOperation(operation:AccountOperation):Promise<AccountResult> {
  return requestAccount({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},operation);
}

export function accountCreate(request:AccountCreateRequest|null):Promise<AccountCreateStatus> {
  return requestAccountCreate({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},request);
}
export function accountDelete(request:AccountDeleteRequest):Promise<AccountDeleteStatus> {
  return requestAccountDelete({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},request);
}
