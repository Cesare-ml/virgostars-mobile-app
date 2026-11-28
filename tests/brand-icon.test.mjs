import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { inflateSync } from 'node:zlib';

const root = new URL('../', import.meta.url);
const pkg = JSON.parse(readFileSync(new URL('package.json', root), 'utf8'));
const config = JSON.parse(readFileSync(new URL('src-tauri/tauri.conf.json', root), 'utf8'));

function pngSize(path) {
  const bytes = readFileSync(new URL(path, root));
  assert.deepEqual(bytes.subarray(0, 8), Buffer.from('89504e470d0a1a0a', 'hex'));
  const crc32 = data => {
    let crc = 0xffffffff;
    for (const byte of data) {
      crc ^= byte;
      for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ (-(crc & 1) & 0xedb88320);
    }
    return (crc ^ 0xffffffff) >>> 0;
  };
  const width = bytes.readUInt32BE(16), height = bytes.readUInt32BE(20), chunks = [];
  assert.deepEqual([...bytes.subarray(24, 29)], [8, 6, 0, 0, 0], 'Expected non-interlaced RGBA PNG');
  let offset = 8, ended = false;
  while (offset < bytes.length) {
    assert.ok(offset + 12 <= bytes.length, 'Truncated PNG chunk');
    const length = bytes.readUInt32BE(offset), end = offset + 12 + length;
    assert.ok(end <= bytes.length, 'PNG chunk exceeds file size');
    const type = bytes.toString('ascii', offset + 4, offset + 8);
    assert.equal(crc32(bytes.subarray(offset + 4, end - 4)), bytes.readUInt32BE(end - 4), `PNG CRC: ${type}`);
    if (type === 'IDAT') chunks.push(bytes.subarray(offset + 8, end - 4));
    offset = end;
    if (type === 'IEND') { ended = true; break; }
  }
  assert.ok(ended && offset === bytes.length && chunks.length > 0, 'Incomplete PNG');
  assert.equal(inflateSync(Buffer.concat(chunks)).length, height * (1 + width * 4), 'Incomplete PNG pixel stream');
  return [width, height];
}

test('mobile brand uses the official raster emblem as launcher icon source', () => {
  assert.equal(pkg.scripts.icons, 'tauri icon src/assets/virgostars-icon.png');
  assert.deepEqual(pngSize('src/assets/virgostars-icon.png'), [512, 512]);
  assert.deepEqual(pngSize('src/assets/virgostars-mark.png'), [512, 512]);
  assert.deepEqual(pngSize('src-tauri/icons/icon.png'), [512, 512]);
  assert.ok(config.bundle.icon.includes('icons/icon.ico'));
  assert.ok(config.bundle.icon.includes('icons/icon.icns'));
  assert.match(pkg.scripts['android:build'], /npm run icons/);
});
