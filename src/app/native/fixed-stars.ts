import {invoke,isTauri} from '@tauri-apps/api/core';
import type {ChartRequestV1} from './chart-calculation-contract';
import {requestFixedStars} from './fixed-stars-contract';

export function fixedStars(request:ChartRequestV1) {
  return requestFixedStars({isNative:isTauri,invoke:(command,args)=>invoke<unknown>(command,args)},request);
}
