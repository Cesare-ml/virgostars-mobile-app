// Resolve the sibling renderer's installed package through its public entry point.
import { createRequire } from 'node:module';

const requireFromCharts = createRequire(new URL('../../astrological-charts/package.json', import.meta.url));
export default requireFromCharts('sharp');
