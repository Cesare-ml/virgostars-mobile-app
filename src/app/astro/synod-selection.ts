import type {SynodRecord} from '../native/synod-events-contract';
const ORDER=['Moon','Mercury','Venus','Mars','Jupiter','Saturn','Uranus','Neptune','Pluto','true Node','true Node Sud','Sun'];
const PHASES=['D1','R2','R3','D4'];
export function orderSynods(records:readonly SynodRecord[]):SynodRecord[] {
  const rank=(name:string)=>{const index=ORDER.indexOf(name);return index<0?ORDER.length:index;};
  return [...records].sort((a,b)=>rank(a.body)-rank(b.body)||a.body.localeCompare(b.body));
}
export function synodInstants(record:SynodRecord):readonly {label:string;millis:number}[] {
  if(record.phaseStartsMillis) return record.phaseStartsMillis.map((millis,index)=>({label:PHASES[index],millis}));
  return record.startMillis===null ? [] : [{label:'start',millis:record.startMillis}];
}
