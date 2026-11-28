import {invoke,isTauri} from '@tauri-apps/api/core';
import {requestSynods} from './synod-events-contract';
export function synodEvents(utcMillis:number) {
  return requestSynods({isNative:isTauri,invoke:(command,args)=>invoke(command,args)},utcMillis);
}
