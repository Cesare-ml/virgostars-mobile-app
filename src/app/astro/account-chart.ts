import type {CivilTimeResult} from './civil-time';
import type {AccountChart} from '../native/account-contract';
import type {AccountResult,AccountStatus,AccountFailure} from '../native/account-contract';
import type {ChartCalculationResult} from '../native/chart-calculation-contract';

export type AccountChartPlan =
  | {kind:'ready';utcIso:string;timeZone:string;latMicro:number;lngMicro:number}
  | {kind:'missing'|'invalid'|'unknown_zone'|'nonexistent'|'ambiguous'};

export function sameAccountChart(a:AccountChart,b:AccountChart):boolean {
  return a.id===b.id && a.name===b.name && a.localDate===b.localDate && a.localTime===b.localTime &&
    a.timeZone===b.timeZone && a.placeName===b.placeName && a.latitudeMicrodegrees===b.latitudeMicrodegrees &&
    a.longitudeMicrodegrees===b.longitudeMicrodegrees;
}

/** Never guess a missing time, place or a repeated local-time occurrence. */
export function planAccountChart(chart:AccountChart,resolve:(civil:string,zone:string,occurrence:''|'earlier'|'later')=>CivilTimeResult,occurrence:''|'earlier'|'later'=''):AccountChartPlan {
  if(chart.localTime===null || chart.timeZone===null || chart.latitudeMicrodegrees===null || chart.longitudeMicrodegrees===null) return {kind:'missing'};
  if(!Number.isSafeInteger(chart.latitudeMicrodegrees) || Math.abs(chart.latitudeMicrodegrees)>90_000_000 ||
     !Number.isSafeInteger(chart.longitudeMicrodegrees) || Math.abs(chart.longitudeMicrodegrees)>180_000_000) return {kind:'invalid'};
  const year=Number(chart.localDate.slice(0,4));
  if(!Number.isInteger(year) || year<1600 || year>2400) return {kind:'invalid'};
  const resolved=resolve(`${chart.localDate}T${chart.localTime}`,chart.timeZone,occurrence);
  return resolved.kind==='ready' ? {kind:'ready',utcIso:resolved.utcIso,timeZone:chart.timeZone,
    latMicro:chart.latitudeMicrodegrees,lngMicro:chart.longitudeMicrodegrees} : resolved;
}

type ReadyPlan=Extract<AccountChartPlan,{kind:'ready'}>;
export type AccountChartOpenResult =
  | {kind:'cancelled'}
  | {kind:'not_available'}
  | {kind:'failure';reason:AccountFailure}
  | {kind:'status';status:AccountStatus}
  | {kind:'changed'|'missing'|'invalid'|'unknown_zone'|'nonexistent'|'calculation';charts:readonly AccountChart[]}
  | {kind:'ambiguous';chart:AccountChart;charts:readonly AccountChart[]}
  | {kind:'ready';chart:AccountChart;charts:readonly AccountChart[];plan:ReadyPlan;result:Extract<ChartCalculationResult,{kind:'ready'}>};

/** Revalidate the remote list and both async boundaries against the current UI session. */
export async function prepareAccountChart(
  original:AccountChart,occurrence:''|'earlier'|'later',
  services:{sync:()=>Promise<AccountResult>;current:()=>boolean;
    resolve:(civil:string,zone:string,occurrence:''|'earlier'|'later')=>CivilTimeResult;
    calculate:(input:{utcIso:string;latMicro:number;lngMicro:number})=>Promise<ChartCalculationResult>},
):Promise<AccountChartOpenResult> {
  const response=await services.sync();
  if(!services.current()) return {kind:'cancelled'};
  if(response.kind==='not_available') return {kind:'not_available'};
  if(response.kind==='failure') return {kind:'failure',reason:response.reason};
  if(response.status!=='synced') return {kind:'status',status:response.status};
  const charts=response.charts;
  const fresh=charts.find(item=>item.id===original.id);
  if(!fresh || !sameAccountChart(original,fresh)) return {kind:'changed',charts};
  const plan=planAccountChart(fresh,services.resolve,occurrence);
  if(plan.kind==='ambiguous') return {kind:'ambiguous',chart:fresh,charts};
  if(plan.kind!=='ready') return {kind:plan.kind,charts};
  const result=await services.calculate({utcIso:plan.utcIso,latMicro:plan.latMicro,lngMicro:plan.lngMicro});
  if(!services.current()) return {kind:'cancelled'};
  if(result.kind!=='ready') return {kind:'calculation',charts};
  return {kind:'ready',chart:fresh,charts,plan,result};
}
