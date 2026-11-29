import test from 'node:test';
import assert from 'node:assert/strict';
import {ASSET_LINKS_URL, ANDROID_PACKAGE, normalizeFingerprint, candidateStatement, checkAssociation} from '../scripts/android-assetlinks.mjs';

const fingerprint = Array(32).fill('a1').join(':');
const canonical = fingerprint.toUpperCase();
const response = (body, status=200, contentType='application/json; charset=utf-8') =>
  new Response(body, {status, headers:{'content-type':contentType}});

test('candidate uses the fixed application package and a validated public fingerprint', () => {
  assert.equal(normalizeFingerprint(fingerprint), canonical);
  assert.deepEqual(candidateStatement(fingerprint), {
    relation:['delegate_permission/common.handle_all_urls'],
    target:{namespace:'android_app',package_name:ANDROID_PACKAGE,sha256_cert_fingerprints:[canonical]},
  });
  for (const bad of ['', 'a1'.repeat(32), Array(31).fill('A1').join(':'), Array(32).fill('GG').join(':')]) {
    assert.throws(() => normalizeFingerprint(bad));
  }
});

test('checks exact host, package, relation and fingerprint without following redirects', async () => {
  const candidate = candidateStatement(fingerprint);
  let calls = 0;
  const fetcher = async (url, options) => {
    calls++;
    assert.equal(url, ASSET_LINKS_URL);
    assert.equal(options.redirect, 'error');
    return response(JSON.stringify([{relation:['other'],target:{}}, candidate]));
  };
  assert.equal(await checkAssociation(fingerprint, fetcher), 'associated');
  assert.equal(calls, 1);
  for (const changed of [
    {...candidate, relation:['other']},
    {...candidate, target:{...candidate.target, package_name:'other.app'}},
    {...candidate, target:{...candidate.target, sha256_cert_fingerprints:[fingerprint]}},
  ]) assert.equal(await checkAssociation(fingerprint, async()=>response(JSON.stringify([changed]))), 'not_associated');
});

test('fails closed for HTML, redirects, bad JSON, oversized bodies and network errors', async () => {
  assert.equal(await checkAssociation(fingerprint, async()=>response('<html>',200,'text/html')), 'content_type');
  assert.equal(await checkAssociation(fingerprint, async()=>response('',404)), 'http_error');
  assert.equal(await checkAssociation(fingerprint, async()=>response('{')), 'invalid_json');
  assert.equal(await checkAssociation(fingerprint, async()=>response('x'.repeat(65537))), 'too_large');
  assert.equal(await checkAssociation(fingerprint, async()=>{throw Error('redirect or unavailable');}), 'network_or_redirect');
});
