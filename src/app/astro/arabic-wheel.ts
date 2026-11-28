import type {ArabicPartRow,LotRow} from './chart-lots';

export type ArabicWheelSelection=Readonly<{part:ArabicPartRow;kleroi:readonly LotRow[]}>;
type House=Readonly<{ascendant:number;mc:number;ds:number;ic:number;house:readonly number[]}>;
type Planet=Readonly<{longitude:number}>;
type RendererChart={planets:Record<string,Planet>;partiArabe:unknown};
type RendererOptions={mostraPartiArabe:boolean;partiArabe:{modalita?:'essenziali'|'abu mashar'|'crea';formulaSelezionataIndex?:number}};
const mod=(n:number)=>((n%360)+360)%360;

/** Pass the verified Studio formula and existing facts to the shared renderer. */
export function applyArabicWheel(chart:RendererChart,options:RendererOptions,house:House,selection:ArabicWheelSelection):boolean {
  const part=selection.part.rendererFormula;
  if(!part || !Number.isFinite(part.lngOffs) || !Number.isFinite(part.longitude) || !Number.isFinite(selection.part.longitude) || !Number.isFinite(house.ascendant) || !Number.isFinite(house.mc) || house.house.length!==12 || !house.house.every(Number.isFinite)) return false;
  const displayedDelta=Math.abs(mod(part.longitude)-mod(selection.part.longitude));
  if(Math.min(displayedDelta,360-displayedDelta)>1e-7) return false;
  const cardinal=part.nomePianetaCardinale,rawHighlight=part.nomePianetaHighlight;
  if(typeof cardinal!=='string' || typeof rawHighlight!=='string') return false;
  // The legacy table has two spellings the renderer cannot resolve itself.
  const highlight=rawHighlight==='MC'?'ASSE-mc':rawHighlight==='DAIMON'?'Daimon':rawHighlight;
  if(cardinal!=='ASSE-ascendant' && !/^CUSP-(?:[0-9]|1[01])$/.test(cardinal)) return false;
  const extra:Record<string,Planet>={};
  for(const lot of selection.kleroi) if((lot.name==='Tyche'||lot.name==='Daimon') && Number.isFinite(lot.longitude)) extra[lot.name]={longitude:lot.longitude};
  let reference:number|undefined;
  if(highlight.startsWith('LNG-')) {
    const value=highlight.slice(4);reference=value.trim()?Number(value):undefined;
  } else if(highlight.startsWith('ASSE-')) {
    const axis=highlight.slice(5);
    reference=axis==='ascendant'?house.ascendant:axis==='ds'?house.ds:axis==='mc'?house.mc:axis==='ic'?house.ic:undefined;
  } else reference=(extra[highlight] ?? chart.planets[highlight])?.longitude;
  if(!Number.isFinite(reference)) return false;
  const delta=Math.abs(mod(reference!+part.lngOffs)-mod(part.longitude));
  if(Math.min(delta,360-delta)>1e-7) return false;
  Object.assign(chart.planets,extra);
  chart.partiArabe={essenziali:[{...part,nomePianetaHighlight:highlight}],abumashar:[]};
  options.mostraPartiArabe=true;
  options.partiArabe={modalita:'essenziali',formulaSelezionataIndex:0};
  return true;
}
