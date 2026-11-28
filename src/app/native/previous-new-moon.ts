import {invoke,isTauri} from '@tauri-apps/api/core';
import {requestPreviousNewMoon} from './previous-new-moon-contract';

export function previousNewMoon(julianDayUt:number) {
  return requestPreviousNewMoon(julianDayUt,{isNative:isTauri,invoke:(command,args)=>invoke<unknown>(command,args)});
}
