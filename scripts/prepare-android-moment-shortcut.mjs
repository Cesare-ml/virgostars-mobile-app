// Prepare only the known generated Android project; generated files stay ignored.
import { readFile, writeFile, mkdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import {createHash} from 'node:crypto';

const marker = 'VIRGOSTARS_MOMENT_SHORTCUT_V1';
const metadata = `            <!-- ${marker} -->\n            <meta-data android:name="android.app.shortcuts" android:resource="@xml/virgostars_moment_shortcuts" />\n`;
const activity = `        <!-- ${marker} -->\n        <activity android:name=".MomentShortcutActivity" android:exported="true" android:excludeFromRecents="true" android:noHistory="true" />\n`;

export function patchManifest(input) {
  const text=input.replace(/\r\n/g,'\n');
  if (text.includes(marker)) {
    if (!text.includes(metadata) || !text.includes(activity)) throw Error('Moment shortcut manifest was modified');
    return text;
  }
  const match=/<activity\b[^>]*android:name="\.MainActivity"[^>]*>[\s\S]*?<\/activity>/.exec(text);
  if (!match || text.includes('android.app.shortcuts') || text.includes('MomentShortcutActivity')) throw Error('Unknown Android shortcut or Activity configuration');
  const patched=match[0].replace(/([ \t]*)<\/activity>$/,`${metadata}$1</activity>`);
  const result=text.slice(0,match.index)+patched+text.slice(match.index+match[0].length);
  if (!result.includes('</application>')) throw Error('Missing Android application');
  return result.replace('</application>',`${activity}    </application>`);
}

const digest=value=>createHash('sha256').update(value).digest('hex');
export async function prepareAndroidMoment(root) {
  const base=resolve(root,'src-tauri/gen/android/app/src/main');
  const manifest=resolve(base,'AndroidManifest.xml');
  const patched=patchManifest(await readFile(manifest,'utf8'));
  const hashesPath=resolve(root,'src-tauri/gen/android/.virgostars-moment-hashes.json');
  let hashes={};
  try {hashes=JSON.parse(await readFile(hashesPath,'utf8'));} catch(error) {if(error.code!=='ENOENT') throw error;}
  const files=[
    ['MomentShortcutActivity.kt','java/it/virgostars/mobile/MomentShortcutActivity.kt'],
    ['moment-shortcuts.xml','res/xml/virgostars_moment_shortcuts.xml'],
    ['moment-strings.xml','res/values/virgostars_moment_strings.xml'],
    ['moment-strings-it.xml','res/values-it/virgostars_moment_strings.xml'],
  ];
  const prepared=[];
  for (const [source,dest] of files) {
    const contents=await readFile(resolve(root,'native/android',source),'utf8');
    const path=resolve(base,dest);
    try {
      const previous=await readFile(path,'utf8');
      if(previous!==contents) {
        if(hashes[dest]!==digest(previous)) throw Error(`Existing generated file differs: ${dest}`);
      }
    }
    catch (error) {if(error.code!=='ENOENT') throw error;}
    prepared.push({path,contents,dest});
  }
  for (const file of prepared) {
    await mkdir(dirname(file.path),{recursive:true});await writeFile(file.path,file.contents,'utf8');
    hashes[file.dest]=digest(file.contents);
  }
  await writeFile(hashesPath,JSON.stringify(hashes,null,2)+'\n','utf8');
  await writeFile(manifest,patched,'utf8');
  console.log('Prepared Android moment shortcut in the local generated project.');
}
if (process.argv[1] && resolve(process.argv[1])===fileURLToPath(import.meta.url)) {
  prepareAndroidMoment(resolve(fileURLToPath(new URL('..',import.meta.url)))).catch(error=>{console.error(`Moment shortcut setup failed: ${error.message}`);process.exitCode=1;});
}
