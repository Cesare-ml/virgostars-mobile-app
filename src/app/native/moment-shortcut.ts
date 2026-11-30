import {invoke} from '@tauri-apps/api/core';

export type MomentCapture={id:string;epochMs:number};
export function validMoment(value:unknown):value is MomentCapture {
  if(!value || typeof value!=='object' || Array.isArray(value)) return false;
  const item=value as Record<string,unknown>;
  return Object.keys(item).length===2 && typeof item['id']==='string'
    && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(item['id'])
    && typeof item['epochMs']==='number' && Number.isSafeInteger(item['epochMs'])
    && item['epochMs']>=946684800000 && item['epochMs']<=4102444800000;
}
export async function peekMoment():Promise<{kind:'ready';capture:MomentCapture|null}|{kind:'unavailable'}> {
  try {
    const value:unknown=await invoke('moment_shortcut_peek');
    if(value===null) return {kind:'ready',capture:null};
    return validMoment(value)?{kind:'ready',capture:value}:{kind:'unavailable'};
  } catch {return {kind:'unavailable'};}
}
export async function acknowledgeMoment(id:string):Promise<boolean> {
  try {await invoke('moment_shortcut_ack',{id});return true;} catch {return false;}
}
