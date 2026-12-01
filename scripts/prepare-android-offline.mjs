// Remove only the previously generated, opt-in account callback from a local
// Android project. Generated files are untracked; unfamiliar edits fail closed.
import {readFile,writeFile} from 'node:fs/promises';
import {resolve} from 'node:path';
import {removeAppLinkActivity,removeAppLinkManifest} from './prepare-android-app-link.mjs';

const root=resolve('src-tauri/gen/android/app/src/main');
const manifest=resolve(root,'AndroidManifest.xml');
const activity=resolve(root,'java/it/virgostars/mobile/MainActivity.kt');
const [oldManifest,oldActivity]=await Promise.all([readFile(manifest,'utf8'),readFile(activity,'utf8')]);
const newManifest=removeAppLinkManifest(oldManifest),newActivity=removeAppLinkActivity(oldActivity);
await writeFile(activity,newActivity,'utf8');
await writeFile(manifest,newManifest,'utf8');
console.log('Prepared Android build without account callback.');
