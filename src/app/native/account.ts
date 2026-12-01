import {invoke,isTauri} from '@tauri-apps/api/core';
import {requestAccount,type AccountOperation,type AccountResult} from './account-contract';
import {requestAccountCreate,type AccountCreateRequest,type AccountCreateStatus} from './account-create-contract';
import {requestAccountDelete,type AccountDeleteRequest,type AccountDeleteStatus} from './account-delete-contract';
import {requestAccountUpdate,type AccountUpdateRequest,type AccountUpdateStatus} from './account-update-contract';
import {requestAccountReconcile,type ReconcileResult} from './account-reconcile-contract';
import {requestAccountInbound,type InboundResult} from './account-inbound-contract';
import {requestConflictView,requestAcceptRemote,requestMergeConflict,requestKeepMissing,type ConflictViewResult,type AcceptRemoteStatus,type MergeConflictRequest,type MergeConflictStatus,type KeepMissingStatus} from './account-conflict-contract';
import {validChartRecord} from './chart-archive-contract';
import {requestAccountFormDraft,type AccountFormDraft,type AccountFormDraftResult} from './account-form-draft-contract';
import {requestAccountImport,type AccountImportResult} from './account-import-contract';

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
export function accountApplySnapshot(protectedChartId:string|null):Promise<InboundResult> {
  return requestAccountInbound({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},protectedChartId);
}
export function accountConflictView(chartId:string):Promise<ConflictViewResult> {
  return requestConflictView({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},chartId,validChartRecord);
}
export function accountAcceptRemote(chartId:string,reviewToken:string):Promise<AcceptRemoteStatus> {
  return requestAcceptRemote({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},chartId,reviewToken);
}
export function accountMergeConflict(request:MergeConflictRequest):Promise<MergeConflictStatus> {
  return requestMergeConflict({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},request);
}
export function accountKeepMissing(chartId:string,remoteId:string):Promise<KeepMissingStatus> {
  return requestKeepMissing({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},chartId,remoteId);
}
export function accountFormDraftRead():Promise<AccountFormDraftResult> {
  return requestAccountFormDraft({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},{operation:'read'});
}
export function accountFormDraftCommit(expected:number,draft:AccountFormDraft|null,binding:string):Promise<AccountFormDraftResult> {
  return requestAccountFormDraft({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},{operation:'commit',binding,expected,draft});
}
export function accountImportSnapshot(binding:string):Promise<AccountImportResult> {
  return requestAccountImport({isNative:isTauri,invoke:(name,args)=>invoke<unknown>(name,args as Record<string,unknown>)},binding);
}
