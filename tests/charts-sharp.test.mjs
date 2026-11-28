import test from 'node:test';
import assert from 'node:assert/strict';
import { copyFile, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

test('renderer sharp is resolved through its public package entry', async () => {
  const root = await mkdtemp(join(tmpdir(), 'virgostars-sharp-'));
  try {
    const scripts = join(root, 'mobile', 'scripts');
    const chart = join(root, 'astrological-charts');
    const sharp = join(chart, 'node_modules', 'sharp');
    await mkdir(scripts, { recursive: true });
    await mkdir(join(sharp, 'dist'), { recursive: true });
    await writeFile(join(chart, 'package.json'), '{}');
    await writeFile(join(sharp, 'package.json'), JSON.stringify({ name: 'sharp', exports: './dist/index.cjs' }));
    await writeFile(join(sharp, 'dist', 'index.cjs'), 'module.exports = { publicEntry: true };');
    await copyFile(new URL('../scripts/charts-sharp.mjs', import.meta.url), join(scripts, 'charts-sharp.mjs'));
    const loaded = await import(pathToFileURL(join(scripts, 'charts-sharp.mjs')).href);
    assert.equal(loaded.default.publicEntry, true);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
