import type {ConflictView} from '../native/account-conflict-contract';
import type {ChartRecordV1} from '../native/chart-archive-contract';
import type {AccountChartCreate,CreatePlan} from './account-chart-create';
import type {CivilTimeResult} from './civil-time';

export type ConflictChoice='local'|'remote';
export type ConflictChoices=Readonly<{name:ConflictChoice;time:ConflictChoice;place:ConflictChoice}>;
export type MergePlan=Readonly<{kind:'ready';chart:ChartRecordV1;payload:AccountChartCreate}>|
  Readonly<{kind:'missing'|'ambiguous'|'invalid'}>;

/** Time and zone form one choice; coordinates and place label form another. */
export function planConflictMerge(view:ConflictView,choices:ConflictChoices,mutationId:string,
  deps:{resolve:(civil:string,zone:string,occurrence:''|'earlier'|'later')=>CivilTimeResult;
    plan:(chart:ChartRecordV1,mutationId:string)=>CreatePlan}):MergePlan {
  const remote=view.remote;
  if(!remote || remote.placeMode!=='manual' || !remote.localTime || !remote.timeZone || remote.latitude===null || remote.longitude===null) return {kind:'missing'};
  const resolved=deps.resolve(`${remote.localDate}T${remote.localTime}`,remote.timeZone,'');
  if(resolved.kind==='ambiguous') return {kind:'ambiguous'};
  if(resolved.kind!=='ready') return {kind:'invalid'};
  const local=view.draft;
  const chart:ChartRecordV1={id:view.chartId,name:choices.name==='local'?local.name:remote.name,
    utcIso:choices.time==='local'?local.utcIso:resolved.utcIso,timeZone:choices.time==='local'?local.timeZone:remote.timeZone,
    latMicro:choices.place==='local'?local.latMicro:remote.latitude,lngMicro:choices.place==='local'?local.lngMicro:remote.longitude,
    placeName:choices.place==='local'?local.placeName:remote.placeName};
  const result=deps.plan(chart,mutationId);
  return result.kind==='ready'?{kind:'ready',chart,payload:result.payload}:{kind:'invalid'};
}
