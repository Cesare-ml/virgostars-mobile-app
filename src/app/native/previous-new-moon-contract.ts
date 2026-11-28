export type PreviousNewMoon = Readonly<{kind:'ready';julianDayUt:number;longitudeDeg:number}> |
  Readonly<{kind:'unavailable'|'provider_unavailable'|'invalid_request'|'not_native'|'busy'}>;
export interface PreviousNewMoonPort {
  isNative():boolean;
  invoke(command:'previous_new_moon',args:{request:{protocolVersion:1;julianDayUt:number}}):Promise<unknown>;
}
const field=(object:object,key:string):unknown=>{
  const descriptor=Object.getOwnPropertyDescriptor(object,key);
  if (!descriptor || !descriptor.enumerable || !Object.hasOwn(descriptor,'value')) throw Error('Invalid lunar response');
  return descriptor.value;
};
export async function requestPreviousNewMoon(julianDayUt:number,port:PreviousNewMoonPort):Promise<PreviousNewMoon> {
  if (!Number.isFinite(julianDayUt) || julianDayUt<2_305_447.5 || julianDayUt>=2_598_007.5) return {kind:'invalid_request'};
  if (!port.isNative()) return {kind:'not_native'};
  try {
    const raw=await port.invoke('previous_new_moon',{request:{protocolVersion:1,julianDayUt}});
    if (!raw || typeof raw!=='object' || Array.isArray(raw) ||
        ![Object.prototype,null].includes(Object.getPrototypeOf(raw))) return {kind:'unavailable'};
    if (field(raw,'protocolVersion')!==1) return {kind:'unavailable'};
    const status=field(raw,'status'),instant=field(raw,'julianDayUt'),longitude=field(raw,'longitudeDeg');
    if (status!=='ok') {
      if (instant!==null || longitude!==null) return {kind:'unavailable'};
      return {kind:status==='provider_unavailable' || status==='invalid_request' || status==='busy' ? status : 'unavailable'};
    }
    if (typeof instant!=='number' || !Number.isFinite(instant) || instant>julianDayUt || instant<julianDayUt-35 ||
        typeof longitude!=='number' || !Number.isFinite(longitude) || longitude<0 || longitude>=360) return {kind:'unavailable'};
    return {kind:'ready',julianDayUt:instant,longitudeDeg:longitude};
  } catch {return {kind:'unavailable'};}
}
