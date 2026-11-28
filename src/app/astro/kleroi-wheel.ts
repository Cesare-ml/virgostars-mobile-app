import type {LotRow} from './chart-lots';

const PRINCIPAL = new Set(['Tyche','Daimon','Basis','Ananke']);
const PLANETARY = new Set(['Eros','Hermes','Tolma','Nike','Nemesi']);
export type KleroiFilter = 'all' | 'principal' | 'planetary';

/** Keep Studio's two groups and omit unsupported or missing lots. */
export function filterWheelKleroi(rows:readonly LotRow[], filter:KleroiFilter):LotRow[] {
  return rows.filter(row => Number.isFinite(row.longitude) && row.longitude >= 0 && row.longitude < 360 &&
    (filter === 'all' ? PRINCIPAL.has(row.name) || PLANETARY.has(row.name) :
      filter === 'principal' ? PRINCIPAL.has(row.name) : filter === 'planetary' && PLANETARY.has(row.name)));
}

/** Supply already computed positions to the shared renderer; do not calculate astrology here. */
export function applyWheelKleroi(chart:{planets:Record<string,unknown>}, options:{kleros?:string;
  settaggi:{elementi_celesti:unknown}}, rows:readonly LotRow[]):void {
  if (!rows.length) return;
  const points=options.settaggi.elementi_celesti as Record<string,{aspVerso:boolean}>;
  const valid=filterWheelKleroi(rows,'all').filter(row => !!points[row.name]);
  if (!valid.length) return;
  options.kleros='visualizza sorti';
  for (const row of valid) {
    chart.planets[row.name]={longitude:row.longitude};
    points[row.name].aspVerso=true;
  }
}
