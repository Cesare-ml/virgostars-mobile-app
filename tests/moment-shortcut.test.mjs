import test from 'node:test';
import assert from 'node:assert/strict';
import {patchManifest,prepareAndroidMoment} from '../scripts/prepare-android-moment-shortcut.mjs';
import {mkdtemp,mkdir,readFile,writeFile,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {dirname,join,resolve} from 'node:path';
import {validMoment} from '../src/app/native/moment-shortcut.ts';
import {instantToCivilExact,civilTimeToUtc} from '../src/app/astro/civil-time.ts';

const manifest=`<manifest xmlns:android="http://schemas.android.com/apk/res/android">
  <application><activity android:name=".MainActivity" android:exported="true">
    <intent-filter><action android:name="android.intent.action.MAIN" /></intent-filter>
  </activity></application>
</manifest>\n`;
test('Android shortcut is generated once and does not replace unknown existing shortcuts',()=>{
  const output=patchManifest(manifest);
  assert.match(output,/android\.app\.shortcuts/);
  assert.match(output,/android:name="\.MomentShortcutActivity"/);
  assert.equal(patchManifest(output),output);
  assert.throws(()=>patchManifest(manifest.replace('.MainActivity','.Other')));
  assert.throws(()=>patchManifest(manifest.replace('</application>','<meta-data android:name="android.app.shortcuts" /></application>')));
  assert.throws(()=>patchManifest(output.replace('android:excludeFromRecents="true"','android:excludeFromRecents="false"')));
});
test('capture is bounded and preserves the exact millisecond across a DST overlap',()=>{
  const epochMs=Date.parse('2026-10-25T01:30:04.123Z');
  const value={id:'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa',epochMs};
  assert.equal(validMoment(value),true);
  for(const invalid of [{...value,id:'../a'}, {...value,epochMs:NaN},{...value,epochMs:0},{...value,extra:1},null]) assert.equal(validMoment(invalid),false);
  const civil=instantToCivilExact(epochMs,'Europe/Rome');
  assert.ok(civil);assert.equal(civil.occurrence,'later');
  const resolved=civilTimeToUtc(civil.civil,'Europe/Rome',civil.occurrence);
  assert.equal(resolved.kind,'ready');assert.equal(Date.parse(resolved.utcIso),epochMs);
});
test('generation updates only files previously generated without local edits',async()=>{
  const root=await mkdtemp(join(tmpdir(),'vs-moment-generation-'));
  assert.equal(dirname(resolve(root)),resolve(tmpdir()));
  try {
    const native=join(root,'native','android'),base=join(root,'src-tauri','gen','android','app','src','main');
    await mkdir(native,{recursive:true});await mkdir(base,{recursive:true});
    await writeFile(join(base,'AndroidManifest.xml'),manifest);
    for(const name of ['MomentShortcutActivity.kt','moment-shortcuts.xml','moment-strings.xml','moment-strings-it.xml']) await writeFile(join(native,name),`source-${name}`);
    await prepareAndroidMoment(root);await prepareAndroidMoment(root);
    const source=join(native,'MomentShortcutActivity.kt');
    const generated=join(base,'java','it','virgostars','mobile','MomentShortcutActivity.kt');
    await writeFile(source,'new version');await prepareAndroidMoment(root);
    assert.equal(await readFile(generated,'utf8'),'new version');
    await writeFile(generated,'local customization');await writeFile(source,'another version');
    await assert.rejects(prepareAndroidMoment(root),/Existing generated file differs/);
    assert.equal(await readFile(generated,'utf8'),'local customization');
  } finally {await rm(root,{recursive:true,force:true});}
});
