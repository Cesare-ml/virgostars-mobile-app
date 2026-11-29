import {pathToFileURL} from 'node:url';

// The certificate fingerprint is public; this script never reads a signing key.
export const ASSET_LINKS_URL = 'https://virgostars.it/.well-known/assetlinks.json';
export const ANDROID_PACKAGE = 'it.virgostars.mobile';
const RELATION = 'delegate_permission/common.handle_all_urls';
const MAX_BYTES = 64 * 1024;

export function normalizeFingerprint(value) {
  if (typeof value !== 'string' || !/^(?:[0-9a-fA-F]{2}:){31}[0-9a-fA-F]{2}$/.test(value)) {
    throw new Error('Expected a colon-separated SHA-256 certificate fingerprint');
  }
  return value.toUpperCase();
}

/** A candidate statement for review; merge with any existing site statements. */
export function candidateStatement(fingerprint) {
  return {relation:[RELATION],target:{namespace:'android_app',package_name:ANDROID_PACKAGE,
    sha256_cert_fingerprints:[normalizeFingerprint(fingerprint)]}};
}

/** Check the fixed public host; never follow redirects or print server contents. */
export async function checkAssociation(fingerprint, fetcher = globalThis.fetch) {
  const expected = normalizeFingerprint(fingerprint);
  let response;
  try {
    response = await fetcher(ASSET_LINKS_URL, {redirect:'error',signal:AbortSignal.timeout(10000),headers:{accept:'application/json'}});
  } catch { return 'network_or_redirect'; }
  if (response.status !== 200) return 'http_error';
  if (!/^application\/json(?:\s*;|\s*$)/i.test(response.headers.get('content-type') ?? '')) return 'content_type';
  if (!response.body) return 'invalid_json';
  let size = 0;
  const chunks = [];
  try {
    for await (const chunk of response.body) {
      size += chunk.byteLength;
      if (size > MAX_BYTES) return 'too_large';
      chunks.push(chunk);
    }
    const body = new Uint8Array(size);
    let offset = 0;
    for (const chunk of chunks) { body.set(chunk, offset); offset += chunk.byteLength; }
    const statements = JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(body));
    if (!Array.isArray(statements)) return 'invalid_json';
    return statements.some(statement => statement && typeof statement === 'object' &&
      Array.isArray(statement.relation) && statement.relation.includes(RELATION) &&
      statement.target?.namespace === 'android_app' && statement.target.package_name === ANDROID_PACKAGE &&
      Array.isArray(statement.target.sha256_cert_fingerprints) &&
      statement.target.sha256_cert_fingerprints.includes(expected)) ? 'associated' : 'not_associated';
  } catch { return 'invalid_json'; }
}

async function main(args) {
  const [mode, fingerprint, ...extra] = args;
  if (extra.length || !fingerprint || !['candidate','check'].includes(mode)) {
    throw new Error('Usage: node scripts/android-assetlinks.mjs <candidate|check> <public-SHA256-fingerprint>');
  }
  if (mode === 'candidate') {
    process.stdout.write(JSON.stringify([candidateStatement(fingerprint)], null, 2) + '\n');
  } else {
    const result = await checkAssociation(fingerprint);
    process.stdout.write(result + '\n');
    if (result !== 'associated') process.exitCode = 1;
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv.slice(2)).catch(error => { process.stderr.write(error.message + '\n'); process.exitCode = 2; });
}
