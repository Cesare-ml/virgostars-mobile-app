# Android v1 — scope and implementation checkpoint

## First Android release scope — 1 December 2026

The maintainer removed account sign-in, registration and account synchronization
from the first release. Its standard build uses the local encrypted archive,
does not enable the experimental Android account/sync features, and removes the
opt-in account callback from the generated Android project before packaging.
The experimental code and earlier account checkpoints below remain available
for later work; they do not describe an enabled release feature.

The local archive can read a compatible v5 archive created by an earlier
experimental beta without downgrading it: account-owned charts remain hidden
and linked or queued charts stay protected, while device-local charts remain
available. No account data or pending operations are deleted by this change.
This compatibility has synthetic tests; physical-device upgrade verification
is still required.

## Android usability and bundled data — 1 December 2026

The Android build configuration stages the Desktop base DE441 slice, USNO
tables, Chiron kernel, fixed-star catalogue and recorded synod archive from
local Desktop build inputs. Android extracts these packaged files into a
versioned app-private directory on first use; earlier imported files are not
deleted. The app no longer exposes file pickers for these datasets. The base
slice covers the Desktop 1000–2200 profile, but that is not the usable date
range: the current mobile request validator permits 1600–2400 and the time
model imposes further limits. The Desktop package downloader and multi-pack
calculation are not yet integrated on mobile, so expanding the date range is
not available. The Android build fails when the required local inputs
are missing or differ from the staged version. Datasets are not committed.

The chart uses colour skins, Kleros and dodecatemoria have chart navigation
sections, and location/election is temporarily hidden. Android back navigation
uses the WebView history and respects the existing draft cancellation path.
The solar resonator is displayed behind the transparent canvas so it remains
visible on light and dark surfaces; the separate, currently hidden PNG export
does not yet composite this host-side image.
The chart can display fixed-star markers and open a detail card by touch,
including Desktop catalogue interpretations for matching contacts. The current
shared renderer still limits that ring to 32 markers; it is not full Desktop
parity. Synthetic Chromium tests cover navigation, touch selection, colour
and chart rendering. APKs with data and the later graphic refinements were
installed and started on a Pixel 8 Pro; all packaged data were extracted.
The maintainer confirmed the solar resonator and chart colours are visible
on that device. Detailed visual and touch acceptance remain open. Account and
synchronization remain gated separately.

Status: **Prototype / incomplete**, 20 November 2026. The requested first
version keeps the existing features, adds account sign-in and chart sync and
dodecatemoria, improves the interface, then proceeds to Android publication
after the application and release gates are ready.

## MVP scope decision — 1 December 2026

The first MVP is Android-only. iPhone and iOS are outside its scope; existing
iOS workflows are retained for later work. The app connects to the same
VirgoStars backend used by the other services: references below to an "Android
backend" mean Android-specific routes, permissions and configuration within
that shared backend, not a separate service.

The maintainer will validate astrological behavior manually by using the app;
separate independent scientific validation is not an MVP prerequisite. An
additional asset-review step is not included in the MVP scope by maintainer
decision. These decisions do not record a completed test or establish the
legal status of any asset. The requested account and synchronization work,
working Android builds, and practical device testing remain in scope.

## Private tester build — 1 December 2026

An Android ARM64 debug APK was built locally from mobile source commit
`425111202d5966d33011f818d8635b782340f215` with
`android-write-sync-experimental` and the experimental account configuration.
It includes the offline city catalog, moment shortcut and candidate App Link;
its package is `it.virgostars.mobile`, minimum Android API 24. APK signature
verification and package inspection passed; SHA-256:
`17f8b95e708720ded78b0a807ea927c16ba343ddada3583edeae31da15ae2d23`.
This is a debuggable, debug-signed private test artifact, not a release build.
On 1 December this APK was installed as an update on a connected Pixel 8 Pro
(Android API 37), without clearing the app data. Android accepted its existing
signature; the app process started and the maintainer confirmed the screen
opened. This is a startup smoke test, not a login, synchronization, data
migration or calculation test. DE441 and other optional data remain separately supplied.
An online check for the debug certificate's public App Link association returned
a non-JSON content type; account sign-in and sync are not ready for live testing.
The device also reported the domain association as unverified. The backend and
web association candidates have since been merged in the shared repository,
but had not been deployed when checked. A production database preflight passed
in read-only mode; the installed backend differs from the candidate and still
needs a compatible staged rollout and authenticated end-to-end testing.
The APK is a local artifact and is not included in the repository.

## Implemented in this working tree

- A fixed-star list can import a user-supplied Desktop-compatible catalogue and
  use the external DE441 kernel. The catalogue is not included; wheel markers,
  contacts, independent numerical validation and device testing remain open.
  See [fixed-star limitations](FIXED_STARS.md).
- Transits and synastry comparison controls are available as prototypes. They
  reuse the shared renderer and directional aspect calculations; synastry can
  reverse the aspect and house-placement lists. When the charts have no common
  house system the wheel is unavailable instead of guessing. Synthetic browser
  checks exercise comparison selection, both directions, house fallback and a
  stale calculation; physical-device and numerical validation remain open.
- On 28 November 2026, an Android 36.1 x86_64 disposable emulator ran the
  `62e0899` debug build with the optional local Swiss/Moshier provider and open
  glyphs. A WebView-driven test saved and deleted one fictional chart, selected
  current-sky transits, reversed synastry aspects and opened house placements.
  The check was repeated from a different chart panel. This was not a hardware
  touch test, a VirgoStars-Ephemeris comparison, a scientific validation or a
  distributable build; the local APK included the staged desktop city catalog.
  To repeat on a disposable emulator with the same local-only provider, forward
  its WebView DevTools socket to a local port, then set the environment variables
  `VIRGOSTARS_ANDROID_COMPARISON_TEST=1` and `VIRGOSTARS_WEBVIEW_PORT` to that
  port before running `node scripts/smoke-android-comparisons.mjs`. The test
  creates a randomly identified fictional archive record and removes it after
  the check; interruption may leave it behind. Do not point it at an
  installation containing personal data.
- Elementi can show the available traditional planets' dodecatemoria using the
  existing shared calculation and selected house system. This is a local view;
  browser and unit tests do not constitute a physical-device or scientific test.
- The natal and transit wheel can show all visible dodecatemoria or a selected
  traditional planet; synastry suspends this overlay, and a hidden or missing
  selection resets to all. Synthetic Chromium tests compared the rendered wheel
  using the pinned shared renderer and checked animation cleanup; this does not
  establish physical-device behavior or numerical correctness.
- A WebView-driven test on an isolated Android 36.1 x86_64 emulator selected
  the Moon projection, checked transit display and synastry suspension, and
  removed its fictional archive record. A 320×640 screenshot was inspected
  after enlarging the selector; the build used synthetic artwork, open glyphs,
  the local-only Swiss/Moshier provider and the staged desktop city catalog.
  The emulator's Pixel Launcher reported not responding during simultaneous
  builds; no app performance or physical-device conclusion follows from this.
- The `android-login-experimental` Rust feature compiles isolated PKCE attempt,
  callback, token-exchange and session-verification primitives; it is off by default and registers no
  IPC or permissions. They generate random state/verifier and S256 challenge,
  check a one-use HTTPS callback and expiry, and validate a bounded token
  response using a fake transport. A returned grant is unverified until an authenticated session
  response matches the permitted scope and supplies a valid profile reference;
  the session check also uses a fake transport.
  The callback helper does not itself verify the app's domain. Rust harness
  tests and Android ARM64/x86_64 `cargo check` with both the normal app features
  and the experimental feature enabled passed;
  this is not an APK, device test, login or working synchronization.
- The separate, default-off `android-login-https-experimental` feature adds a
  native blocking HTTPS transport for the fixed token and session endpoints.
  It is not registered with Tauri, invoked by the app or exposed to the WebView;
  no real service request has been made. It limits response sizes and timeouts,
  checks certificates and hostnames, and disables redirects and automatic
  retries. A local synthetic TLS test checks rejection of untrusted certificates
  and mismatched hostnames as well as redirect handling.
  It currently embeds a pinned Mozilla root certificate snapshot: Android's
  platform verifier requires [additional initialization](https://docs.rs/rustls-platform-verifier/latest/rustls_platform_verifier/android/index.html).
  Platform trust behavior, revocation and certificate updates require a release
  decision and security review before activation. HTTP/TLS libraries may keep
  transient copies of sensitive values despite wiping owned request buffers.
- An experimental native snapshot reader, also off by default, uses only a
  verified session and checks that the snapshot cursor epoch matches that
  session's profile. It reads the fixed HTTPS snapshot endpoint with an 8 MiB
  cap, rejects duplicate IDs, unknown fields and unexpected notes, and keeps
  the accepted JSON unchanged, including unknown birth times or locations.
  Invalid, oversized or incompatible responses fail as a whole. It does not
  calculate UTC instants, write the local archive, synchronize changes or expose
  data through IPC. JSON parsing and HTTP/TLS may retain temporary copies in
  native memory. Semantic validation and lossless transactional conversion
  remain necessary before any future import. Tests use synthetic data only;
  no real account or service request has been exercised.
- The `android-snapshot-cache-experimental` feature adds a separate encrypted
  snapshot cache prototype. It checks the verified profile on read and write,
  rejects stale responses using a baseline captured before network I/O and a
  single-process lock, and
  preserves the previous ciphertext on failed or interrupted replacement. It
  can provision a separate Keystore-wrapped cache key only when the cache is
  empty; missing keys never replace keys for existing data. Its per-profile
  hashed filenames are pseudonymous, and one cache key can encrypt multiple
  profiles; this is not independent per-account key isolation. Possession of
  an unexpired in-memory session alone cannot establish that authorization
  remains active.
  An explicit offline access/revocation policy, safe key provisioning and
  device-level interrupted-write testing also remain open. The existing local
  chart archive is neither migrated nor changed by this prototype.
- The experimental account snapshot validates real Gregorian dates and clock
  values using Desktop-derived civil rules, preserving unknown times as null.
  A response with a cursor older than the cached cursor for the same verified
  profile is rejected before replacing the encrypted cache; equal and newer
  cursors remain eligible. Synthetic tests exercise this through the native
  coordinator as well as the cache. This is read-only and does not implement
  editable archive import, bidirectional sync or a production login.
  HTTP 408, 429 and 5xx during snapshot or grant revalidation are treated as
  temporary network failures without replacing the cache or dropping the
  still-unexpired in-memory session; 401/403 still reject the grant. Cached
  snapshots with previously accepted invalid civil values fail closed and are
  not automatically erased or migrated.
- The default-off `android-login-coordinator-experimental` feature connects the
  native PKCE attempt, token exchange, verified session, snapshot reader and
  encrypted cache. The coordinator rechecks the server session after download,
  verifies the same in-memory session is still current before committing and
  allows local sign-out during network I/O. A native Android browser launcher
  uses an ACTION_VIEW intent with a browser selector; this follows the
  [Android Intent selector contract](https://developer.android.com/reference/android/content/Intent#setSelector(android.content.Intent)).
  It has compiled for ARM64 and x86_64 but has not been run on a device. An
  integrated Rust test uses a synthetic browser and server to cover PKCE,
  profile binding, revocation, cache encryption and switching accounts during
  download. Local sign-out does not revoke the server grant. A revocation may
  still occur after the last server check, and the coordinator runs on a native
  worker. Android backend authorization and verified domain association remain
  outstanding.
- A separate Desktop-derived refresh-rotation candidate marks a one-use token
  in flight before dispatch and refuses replay after an uncertain response. Its
  encrypted single-profile store accepts a dedicated pre-provisioned native key,
  rejects unreadable existing data, and stores no plaintext token. It rejects a
  replacement whose verified session or profile does not match. Synthetic
  host tests cover interrupted responses and reopening the file; Android ARM64
  compiles. This is not a process-crash or physical-device test.
  The backend has a default-off staging candidate for Android refresh credentials. Concurrent
  login/logout, server revocation, OS lifecycle and real-device behavior must
  be integrated and tested before this can establish persistent sessions.
- An additional isolated native refresh adapter uses the existing fixed token
  endpoint, bounded HTTPS transport and session verifier. It rejects widened
  scopes, malformed responses, reused replacement tokens and unverifiable
  sessions; an uncertain response leaves the old token in flight. Synthetic
  tests exercise the adapter and rotation together. The adapter has not been
  exercised against a staging server or a real account.
- An isolated native lifecycle now requests a persistent read-only grant on
  initial PKCE exchange, verifies the profile before storing the credential,
  and refuses to replace an existing credential. A dedicated key can be
  provisioned only when its data directory has no existing or interrupted
  writes. Disconnect records a revocation-pending state before contacting the
  idempotent endpoint; a lost reply blocks refresh and permits revocation retry.
  Host tests cover initial login, encrypted store reopening, rotation and
  disconnect with a synthetic server. A separate persistent coordinator now
  serializes initial login, restart refresh and logout, prevents a new login
  while a credential exists, and blocks resume while disconnection is pending.
  Synthetic threaded tests exercise logout during an in-flight resume; it
  waits for rotation, revokes the replacement, and leaves no connected session.
  On a successful token response, the first exchange now stores an
  encrypted revocation-pending credential before session verification. If
  verification or the subsequent write fails, a later disconnect can revoke
  it; if the provisional write itself fails, the client attempts immediate
  revocation. Lost token responses, process interruption before that write,
  and failed or uncertain immediate revocation can still leave orphaned server
  grants. Operating-system lifecycle and physical-device behavior remain open.
- A separate default-off `android-persistent-account-experimental` feature now
  connects this coordinator to a dedicated Android Keystore-wrapped key and
  the opt-in account IPC. After restart the interface reports a restorable
  account and requires explicit resume; status queries do not rotate tokens.
  An ambiguous rotation or disconnect exposes a recovery state with an explicit
  revocation retry before a new login. Tokens and callback URLs remain native.
  The existing `android-account-ui-experimental` feature retains its temporary
  session behavior. Both modes remain read-only: neither imports account charts
  into the editable archive nor synchronizes edits and deletions. The new mode
  has passed synthetic tests and ARM64 compilation, but no real-account,
  staging, Keystore lifecycle, OS-restart or device test; it uses the existing
  fixed service endpoints and does not activate the backend in production.
- The opt-in `npm run android:app-link:prepare` command patches only a compatible
  local Tauri-generated Android project with the candidate callback
  `https://virgostars.it/android/oauth/callback`. The Activity takes matching
  callbacks out of cold-start and warm-start intents before handing them to
  Tauri plugins, and exposes a one-use native queue for the Rust coordinator.
  It refuses unfamiliar generated Activity customizations. A local x86_64
  debug APK compiled with this Activity and its manifest contains the exact
  auto-verified filter; no emulator or physical-device callback test was run.
  The generated project is ignored, and running the preparation command neither
  configures the website's Digital Asset Links nor enables a backend redirect.
  Android/Java may retain transient String copies of the callback.
- `android-account-ui-experimental` and the separate
  `src-tauri/tauri.android-account-experimental.conf.json` enable a bounded,
  explicitly permissioned native account command and a read-only account list
  in the archive. The default build registers no account command and hides the
  section. This test build requests only read scope and rejects a token or
  verified session carrying a broader scope; it keeps the access credential
  in native memory and uses a separate encrypted cache; it does not persist a
  refresh token, automatically import into the local editable archive, or
  synchronize edits and deletions. A remote chart can be calculated locally
  after another verified snapshot refresh if its civil time, time zone and
  coordinates are available; repeated local times require an explicit choice,
  and missing or nonexistent values are not guessed. The temporary account
  chart and list are cleared on backgrounding or sign-out; the list is also
  cleared before a fresh sync. An explicit save can create a separate local
  copy. A test x86_64 emulator confirmed the archive, opening
  the external browser, rejecting a synthetic wrong-state callback without
  displaying it, and cancellation. No real authorization, domain verification,
  server synchronization or Android physical-device test was performed.

  For an **unreleased local test build**, first run `npm run android:init` and
  `npm run android:app-link:prepare`, then run
  `npx tauri android build --debug --target x86_64 --apk --features android-account-ui-experimental --config src-tauri/tauri.android-account-experimental.conf.json`.
  The APK uses local private glyphs and is not cleared for distribution.
  To compile the separate persistent test path, replace the feature with
  `android-persistent-account-experimental`. It still targets the fixed
  service origin and requires separately enabled server support and verified
  Android App Links; compiling it does not enable those dependencies.

## Login and sync: remaining implementation

The currently deployed Desktop path is not sufficient to claim Android support.
The inspected backend candidate includes a fixed Android redirect and a
separately gated, read-only Android session and refresh path for staging; this
does not establish that the path is active or verified in production. The
Desktop candidate itself still needs a real-account end-to-end check. Do not
use its desktop client identity or loopback redirect to bypass the Android
restrictions.

The backend source now includes separately gated Android permissions for create
and management, plus checked update and deletion operations. These compare a
client-supplied baseline with the owner-scoped record and use HMAC preconditions
and idempotent mutation receipts. They remain staging candidates: merged source
does not establish that the services have been deployed or enabled.

An isolated create-payload planner now checks an existing local chart against the
candidate server's representable fields, retaining the exact UTC instant and an
explicit retry mutation ID. It refuses empty names, oversized place names,
subsecond instants, ambiguous civil times and observable time-zone database
disagreements; it sends no groups and never truncates data. Synthetic tests cover
these checks. The experimental create and checked-delete paths use the planner;
the server remains the authority on validity and its time-zone database may still
differ from the device's.

An additional default-off native create-outbox prototype stores the original
payload and mutation ID in the same encrypted SQLite archive as the local chart.
It checks the selected chart has not changed, binds pending entries to the
verified account profile, and atomically replaces a confirmed pending creation
with a remote link. Retry and acknowledgement replay use the same identifiers;
other profiles cannot read or acknowledge the entry. Pending and linked charts
remain protected from ordinary local edits and deletion. A first enqueue upgrades the sealed
archive from schema 1 to 2; older app versions refuse schema 2. Normal builds do
not enqueue or upgrade archives. Local tests exercise encryption, reload,
conflict, account separation and failed staging writes, not Android lifecycle
or power-loss behavior.

An opt-in native transport prototype can submit that persisted payload to the
fixed HTTPS creation endpoint and recheck the same verified session before and
after the request. Only an exact bounded success response commits the local
link; a lost response, invalid response or failed revalidation keeps the same
mutation for retry. With `android-write-sync-experimental`, persistent login
requests the separate creation permission, accepts a server-verified create
scope and exposes a typed command. The archive screen offers a confirmation
for one local chart when that permission is active. An uncertain retry reloads
the original encrypted payload and mutation rather than generating a second
server operation. A separate, unchecked management consent is required for
checked deletion. The Android client compares the locally displayed baseline
against the server before queuing an encrypted deletion, and preserves both the
chart and its mutation when the result is uncertain. Only a verified server
acknowledgement removes the local chart. A confirmed conflict keeps the local
chart and offers an explicit choice to keep it for comparison. Deletion upgrades
the sealed archive to schema 3; older versions refuse that schema. Other account
builds return unavailable for these commands.

The same opt-in build can update a linked chart with the separate write scope.
The original and replacement inputs are checked for representability; an
account-bound encrypted draft and mutation ID are persisted before attempting
the network request. A checked preparation compares the original with the
server, and its precondition is persisted before the update is sent. The local
chart is replaced only after a validated acknowledgement. Retry after a lost
response reuses the saved mutation, precondition and draft. A confirmed conflict
preserves the draft; the user can retain it as an unlinked local chart while the
server version stays in the account. Pending updates block deletion. This upgrades
the sealed archive to schema 4; older versions refuse that schema. These are
synthetic client tests, not evidence of deployed or device-tested synchronization.
The baseline comparison covers only fields the mobile archive can represent.
The server fingerprint protects the interval after preparation, but it does not
prove that unseen online fields were unchanged before preparation. The backend
candidate therefore refuses checked deletion when unseen content, an unknown
field, a non-default classification or the account-chart designation is present.
Checked deletion otherwise removes the complete online chart. A full baseline or
another verified concurrency mechanism is required before production deletion.

When a checked deletion is rejected or has a confirmed conflict, the user can
confirm keeping a separate device-local copy. The native transaction removes
the conflict, account link and ownership marker together while retaining the
chart; a pending or unconfirmed deletion cannot be discarded this way. The
operation does not change the online chart, which may be imported separately on
a later pass if it still exists. A lost local acknowledgement is reported as unconfirmed. This path is
locally tested and has not been validated on a device or live service.

While a verified account session is active and the app is in the foreground, a
bounded reconciliation pass retries persisted creates, updates and prepared
deletions before refreshing the remote snapshot. It uses the original encrypted
mutation and stops after an uncertain network result; conflicts remain stored
and each reported conflict is surfaced independently for an explicit choice.
Within the current process a profile-bound cursor rotates the starting chart
after each attempted operation, so a repeatedly uncertain request does not
starve unrelated queued writes. A pass still stops on an uncertain response;
later passes replay the original durable mutation rather than inventing a new
one. The cursor is not persisted and a restart may start the scan over.
Exact, bounded creation responses can identify a full online archive, rejected
data, a mutation conflict, insufficient write permission or rate limiting.
The affected chart is marked in the UI and the original operation remains
queued: even a rejection of the latest attempt does not prove that an earlier
request cannot still complete. Freeing online space can allow a later retry;
there is no safe cancellation or general recovery for rejected creates yet.
The Android create transport retains bounded JSON bodies only for the specific
HTTP error statuses needed for this classification; other error bodies remain
redacted. This has synthetic local HTTP coverage, not live-service validation.
The report is profile-bound and calls
out work for which the current session lacks permission. Passes are retried on
connection/foreground and on a timer; they do not run while the app is closed.
The app also attempts to resume a previously consented persistent session when
it returns to the foreground or connectivity returns. An ambiguous refresh is
not replayed: the existing recovery-required state remains authoritative.
Unprepared offline deletions and complete inbound reconciliation are not
provided by this pass. A separate import pass is described below.

A separate opt-in inbound pass examines existing account links against the
verified, profile-bound snapshot. Before applying a projected remote change it
rechecks the exact representable fields against the server, including civil
time and coordinate precision. A bounded native time-zone database refuses
ambiguous or nonexistent civil times; a mismatch with the server also fails
closed. Local queued operations block inbound replacement. Missing remote charts
remain local and are flagged for comparison: snapshot absence or a generic 404
is not treated as an authenticated deletion. The scan is bounded and advances
across passes. Import and account-isolated offline storage are separate paths;
the conflict resolution workflow is not complete.

The opt-in native archive has a tested schema-5 ownership boundary for
account imports. Records explicitly marked as account-owned are visible
only to the active, unexpired native session for that profile; unscoped archive
calls see device-local records only. The profile is not supplied by the
WebView. Existing local charts are never assigned to the first signed-in user.
Earlier builds without experimental write sync rejected schema 5 as newer; the
local-only release now preserves it with account-owned records hidden. In the opt-in
Android build, a foreground synchronization pass scans the verified encrypted
snapshot and imports compatible remote-only charts. It creates the owned
chart, account link and ownership record in one sealed transaction after
checking the live session and exact representable server projection. The first
successful import migrates the archive to schema 5. Unsupported or changed
charts are reported, and a full archive or uncertain response is retried.
Imports wait while that profile has an unconfirmed create, including a second
check inside the archive transaction, to avoid duplicating a remotely created
chart after a lost response. The scan checks up to three new charts per pass
and at most 100 total; further automatic batches are scheduled after 60 seconds.
Manual synchronization can start another pass sooner. Its in-memory cursor is
profile-bound and restart safely rescans.
The import command is bound to the initiating native session, and an in-flight
operation may finish after the app backgrounds. The snapshot is bounded by the
server contract; no absence is interpreted as a deletion. Imported records
contain the mobile-representable projection, not all online-only fields.

Account-owned rows now carry a native ownership marker into the UI. When the
session is lost or the app backgrounds, marked archive entries and active
account-owned views are removed; late archive responses cannot restore a
previous account's entries. Account-owned charts are excluded from startup
preferences. These checks are locally tested; device account switching is not.

A separate native draft-store prototype can persist one partial account-derived
form per verified profile using authenticated encryption and a revisioned
compare-and-swap. A discard is a revisioned tombstone so an older delayed
write cannot restore it. Missing keys, tampering, expiry and cross-profile file
substitution fail closed. An explicitly permissioned experimental native IPC
uses the current verified session rather than accepting a profile from the
WebView. A non-authorizing session fingerprint binds each commit to the exact
native grant and profile that produced the read, so delayed IPC cannot write a
previous account's form under a later account. The experimental form can save
and resume an account-derived draft; a serial queue coalesces rapid changes. A
lost reply is accepted only after exact session, revision and content readback;
a competing version blocks further writes instead of overwriting it. The last
write can still be interrupted by process termination, and autosave and account
switching have not been verified on physical devices. Saving a completed copy
creates an explicitly labelled device-local chart; it does not write online.

For a linked chart absent from the verified snapshot, the user can explicitly
keep the existing chart on the device and unlink it. The operation revalidates
the session, profile, snapshot, link and local record, and refuses to discard
pending work. It does not delete anything online or locally, and a lost reply
is reported as unconfirmed. Snapshot absence is still not an automatic deletion.

For a confirmed queued update conflict, the experimental archive can fetch a
fresh authenticated snapshot and display the retained local draft beside the
online fields. The user may keep the draft as a separate local chart or choose
the online version after an explicit confirmation. The latter is bound to the
reviewed snapshot and mutation, rechecks the server and session, and replaces
the local record and clears the conflict in one sealed archive transaction.
If the reviewed snapshot has no remote chart, a separate explicit confirmation
can remove the local copy and draft after a fresh server not-found check. An
unconfirmed write, changed review data, failed check or unsupported time or
place information keeps the draft intact. For a representable online chart,
the user can also choose the local or online name, date/time/zone, and
place/coordinates as coherent groups. After confirmation, the server version
and session are checked again and the selection is queued as a new update in
the sealed archive. Another concurrent update can still produce a new conflict.
This does not cover all deletion-conflict cases.
An open chart is excluded from automatic inbound replacement while it may have
unsaved edits. A save also uses the chart version captured when it was opened,
so a newer archive version cannot silently become the baseline of an old edit.

Synthetic native tests exercise these paths without a real server; Android
ARM64 compilation and the startup smoke do not establish an account device test.
The current app endpoints are fixed to the public VirgoStars service. The
shared backend contains a separately gated beta candidate, but it has not been
deployed, so this code cannot yet create charts against the public backend.
Before release, provide a reachable verified test environment and App Link,
validate the native civil-time boundary, implement recovery for rejected
operations and test interruption and account switching on devices. Automatic
outbox retry is experimental; bidirectional reconciliation and conflict
handling are not yet complete. Checked writes are an experimental path,
not production write synchronization.

Before enabling the Android path:

1. Define the exact HTTPS App Link, Android package and release/debug signing
   certificate fingerprints. Configure and verify Android App Links and the
   site's Digital Asset Links on actual target devices; never put tokens in URLs.
2. Add server-side Android consent, session, refresh/revocation and the required
   owner-scoped chart operations with explicit authorization and tests. The
   candidate must remain off until staging, migration and rollout gates pass.
3. Implement native system-browser PKCE, cryptographically random one-use
   state/verifier, verified callback, integrate and review the HTTPS transport
   with a staging endpoint, Keystore-protected
   refresh credential and explicit revocation. No token, verifier or code crosses
   the WebView IPC boundary or enters logs.
4. Add encrypted per-account local isolation and transactional synchronization,
   including lossless existing-local-archive handling, pending operations,
   idempotent retries, remote changes, deletion semantics and conflict UI.
   Unknown or unsupported input must be surfaced without inventing birth data.
5. Test two accounts, account switching, offline and revoked sessions, failed
   writes, network ambiguity, conflict, restart, migration, DST and real-device
   App Link verification before calling the integration complete.

## Android release gate

Required ephemeris files are separately supplied; provide a usable data-provisioning
path. The maintainer will validate the astrological features manually using the
app. Complete the Android account and sync flow, device, privacy and security
checks, then prepare the Android distribution artifact and store listing with
the maintainer if publication is requested. The maintainer has excluded a
separate asset-review step from the MVP scope; existing source and licensing
records are not changed by that scope decision. No publication or signing is
performed by this checkpoint.

Android's official guides describe [configuring App Links](https://developer.android.com/training/app-links/add-applinks)
and [verifying their domain association](https://developer.android.com/training/app-links/verify-applinks).

The read-only `scripts/android-assetlinks.mjs` prepares a candidate statement
from a public SHA-256 certificate fingerprint or checks the fixed public
`virgostars.it` association. It does not access a signing key, modify the site,
enable login or establish device verification. Use the certificate of the build
being tested (for Play distribution, the Play app-signing certificate):

```powershell
node scripts/android-assetlinks.mjs candidate 'AA:BB:...'
node scripts/android-assetlinks.mjs check 'AA:BB:...'
```

Replace the example with all 32 colon-separated bytes. Preserve other site
statements when preparing the final JSON; do not publish a debug certificate as
the production identity. An `associated` result checks the hosted JSON only;
Android device verification and the staging login flow remain separate gates.
