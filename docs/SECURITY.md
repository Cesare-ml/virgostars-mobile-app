# Security and privacy

**Android update, 1 December 2026:** the build packages the Desktop base
ephemeris and fixed-star data; file import controls are hidden. Star catalogue
interpretations are returned through the bounded native result and shown as
plain text for matching contacts. The earlier prototype description below is
historical where it says that datasets are not bundled or interpretations are
not returned. Account and synchronization remain experimental.

The Angular CLI development dependency tree pins `glob` 14.0.2 and
`minimatch` 11.0.1 with npm overrides to address their traversal and pattern
matching advisories. These are major-version overrides outside Angular CLI's
declared dependency ranges, so they must be reviewed when updating the CLI or
adding consumers: matching behavior can differ for edge-case patterns. A
synthetic package traversal test checks the app's present build-tool usage;
it does not prove compatibility with every CLI command. Audit results describe
the npm dependency graph at the time of the check, not the Rust dependencies or
the security of the final mobile binary.

Android city search uses a bundled desktop catalog copied to private storage after checksum verification. Search input stays on the device; no file paths or SQL are accepted from the WebView. See [desktop city catalog](DESKTOP_CITIES.md).

**Current version has no login, account cache, remote API calls or synchronization.** The experimental new-chart form accepts local civil time, an IANA zone and coordinates. Save persists those inputs to the encrypted archive before passing a resolved UTC instant and coordinates to a local calculation command. A failed save stops calculation; a failed calculation can leave the saved inputs in the archive. The archive uses an in-memory SQLite database sealed with XChaCha20-Poly1305, a random data key wrapped with AES-GCM by Android Keystore, and Android's no-backup directory; key loss or uninstall makes it unrecoverable. It has no profile isolation or account access controls and has not received an independent security review. See [archive design and limitations](ARCHIVE_CORE_EXPERIMENT.md). Image export controls are currently hidden. Android display preferences are typed non-personal values stored in app-private no-backup files; the older WebView values may remain after migration. Android startup preference stores a mode and an optional local chart UUID in a separate no-backup file; that UUID is a pseudonymous reference, not encrypted chart contents. Place and archive searches are local. The default VirgoStars provider requires external DE441 data; Swiss is explicitly selected, optional and local-only. No data paths are accepted from the WebView. See [display preference persistence](PREFERENCES_PERSISTENCE.md).

On iOS, an explicitly temporary path calculates without saving and retains at most 20 selected charts in app memory until reload or process termination. It does not write those charts to WebView storage or claim a persistent, encrypted archive. Synthetic tests cover this path; OS memory, backups and device lifecycle behavior have not been independently reviewed.

On Android the launcher shortcut for a chart of the moment encrypts each pending
device-clock instant with a dedicated Android Keystore AES-GCM key in the
no-backup directory. The random filename is authenticated with the ciphertext;
filesystem timestamps still reveal when a file was created. The app asks for
the place and does not silently save a chart or read location. It acknowledges
the pending event after a successful local chart save; failed acknowledgement
can lead to the event being offered again. A lost key or unreadable event is not
automatically erased. The shortcut has not been validated on a physical device.
Its exported Activity accepts only the fixed action and ignores all extras;
other apps can nevertheless explicitly invoke that action and fill the bounded
queue or open the app. No chart is created without the user's confirmation.

The opt-in previous-new-moon command accepts a bounded Julian instant and returns an opaque status or a time and longitude; it receives no names, paths or coordinates. It runs at most one bounded search at a time and keeps the provider locked throughout, preventing mixed ephemeris versions. The in-memory UI result is discarded when its chart changes or ephemerides are replaced. See [methods and validation limits](LOTS.md).

The user can choose DE441, USNO, Chiron and fixed-star catalogue data using the platform file picker. Bytes cross the local WebView/native bridge in bounded chunks and are written to app-private storage; file names and paths are not sent to native commands. A temporary file is removed after failure or cancellation, or on the next app start after interruption; the previous installed data is kept until successful replacement, and the USNO set is committed as one bundle. Validation checks structure and sample computations, not authenticity or a trusted checksum; no ephemeris file or star catalogue is bundled or downloaded by the application. The catalogue is app-private but is not encrypted as part of the chart archive; its interpretation strings are not returned to the interface.

The separately supplied historical Studio synod archive uses the same bounded
picker/import boundary and is verified against a pinned SHA-256 and full block
audit. It remains local; its temporary verified snapshot is removed on normal
reader drop but may survive a process interruption. No synod dataset is
bundled or downloaded. See [recorded synods](SYNODIC_TRANSITS.md).

If the native import finalization reply is lost, the app reports an uncertain
outcome: the file may already have been replaced. It invalidates affected
in-memory stars or synods and marks ephemeris-dependent charts for
recalculation. A cancellation before finalization does not commit; a confirmed
successful finalization remains successful even if cancellation was requested
while awaiting its reply. Explicit native validation or storage errors remain
definite failures. Synthetic tests cover these races, not process crashes or
physical-device power loss.

An abandoned import is expired at the next import command after 15 minutes of
inactivity on the process monotonic clock. The cleanup removes only its
app-owned staging file, not the installed data. Successful chunks renew the
deadline; an import already finalizing holds the lock and cannot be expired by
a concurrent command. Clock behavior during device sleep and interrupted writes
still require device validation.

Import file I/O and status validation run on bounded native workers. One
import worker and one status worker can run at a time; cancellation of an IPC
wait does not interrupt a native operation already running. Finalization
retains the session lock and an unconfirmed result remains uncertain.

An opt-in native HTTPS transport is wired only into the experimental Android account command, not the default build. It uses a bundled certificate-root snapshot, which needs an explicit trust-store, revocation and update policy before release. The blocking transport runs on a native worker. See [Android v1 checkpoint](ANDROID_V1_CHECKPOINT.md).

An opt-in Android test configuration connects the native coordinator, a Keystore-wrapped cache key and a minimal account IPC. The default build does not register that command. It requests read-only scope and exposes bounded chart summaries, not tokens or callback URLs, to the WebView. The coordinator rechecks the grant after downloading and prevents a session replaced during the download from writing. Local sign-out is not server revocation, which can still race with the final check. This is not complete account isolation or offline authorization. Profile-derived filenames are pseudonymous; cached chart data remain encrypted on disk.

The opt-in account list can open a remote chart in memory after refreshing the
snapshot and revalidating the session. Only charts with known civil time, time
zone and coordinates can be calculated; repeated local times require the user
to choose an occurrence. A changed remote record, backgrounding or sign-out
cancels an in-flight open. The temporary account chart is cleared on background
or sign-out; a user can explicitly save a separate local copy. This does not
automatically synchronize edits or deletions, and a remote revocation can still
occur after the last server check. No live-account or device test is claimed.

The isolated refresh-rotation candidate uses a dedicated encrypted credential
store with a caller-supplied key. It records an in-flight marker before a
one-use refresh request and never automatically replays an ambiguous token; it
only accepts a replacement for the same verified profile. The default-off
persistent test mode connects it to the Android Keystore, coordinator and
fixed HTTPS endpoint. Device key lifecycle, live service verification and
process interruption behavior remain unresolved before production.

An isolated refresh adapter now reuses the existing fixed HTTPS endpoint and
native session verifier. It only returns a read-only, profile-verified session
and a new token; malformed or ambiguous responses leave the one-use rotation
in flight. It is invoked only by the opt-in persistent test mode, not a released
build, and has not been validated against a real service.

The isolated persistent-login lifecycle checks that its credential store is
empty and available, verifies the server session and profile, then saves the
refresh credential. Key provisioning refuses an existing data or interrupted
write when the key is missing. Disconnect durably marks revocation pending
before an idempotent server request and only deletes authenticated local data
after a confirmed response; a lost response blocks refresh and can be retried.
These functions remain synthetic-test candidates. After an initial exchange response the client first stores
the token as encrypted revocation-pending data, before verifying the session;
verification failure or a failed final write retains that marker. If the first
write fails, the client attempts immediate revocation. A lost token response,
interruption before the first write, or unsuccessful immediate revocation can
still leave a server grant orphaned. A recovery policy is needed for production.
An isolated coordinator serializes persistent login, restart refresh and
disconnect, rejects a second login while a credential exists, and keeps the
current process blocked after an uncertain disconnect. Synthetic concurrency
tests exercise logout during refresh. The coordinator must be the only owner
of its credential store. A separate default-off Android test feature now wires
it to the account IPC and a dedicated Keystore-wrapped key; no real account or
device has been tested and it does not activate production. Restore is explicit,
and an interrupted rotation requires a confirmed server disconnect before a
new login. Its chart synchronization remains read-only.

The experimental snapshot cache also rejects a response whose sequence is older
than the last cached sequence for that verified profile; invalid civil dates or
clock times fail validation instead of being converted or guessed. Transient
HTTP 408, 429 and 5xx on the snapshot or session recheck do not revoke the
still-unexpired in-memory session, and no unverified data is served from the
cache. Previously cached invalid data is not automatically deleted. These are
synthetic-test protections, not a live account rollout.

An opt-in generated Android Activity intercepts the exact proposed HTTPS callback before forwarding intents to Tauri. A native-only one-use queue is consumed by the test account command. The App Link association, signing identities, backend allowlist and real-device callback behavior must be verified before activation; temporary Java String copies cannot be reliably erased.

Before implementing identity, synchronization or release:
1. Use system-browser OAuth 2 authorization code with PKCE, not an embedded login form.
2. Store secrets only in vetted OS-backed secure storage. Never commit passwords, tokens, refresh tokens, certificates, signing keys or private user records.
3. Encrypt user-owned local records with an explicitly tested key lifecycle, and isolate by profile.
4. Use a versioned HTTPS service API. Server validates user ownership; a mobile login never grants wider data access.
5. Atomically store each local edit with an outbox mutation. Reconcile by revisions; surface conflicts instead of silent last-write-wins.
6. Explicitly document offline revocation limitations, device loss and profile deletion.
7. Audit Android exported components, intent/deep link validation, WebView settings, permissions, CSP, dependencies and store disclosure.
8. Review Apple Keychain, background execution and privacy prompts independently when iOS work begins.

Do not upload logs containing natal data, access tokens or personal identifiers. Vulnerabilities should be disclosed privately to maintainers; do not open a public issue containing an exploit or secrets.

Scoped iOS GitHub Actions workflows compile unsigned simulator previews and unsigned real-device `iPhoneOS/arm64` IPA test artifacts with generated OFL glyphs, without shipping the Android city catalog or privately approved artwork. The personal Sideloadly IPA is **unsigned**, requires local re-signing by the tester and is not an App Store or public release. Signing credentials are permitted only in a protected manual `ios-distribution` environment after rights approval. There is no unattended store publication or cloud deployment. See [iOS build guide](IOS.md).

Dependency audit snapshot, 2026-11-28: with Angular CLI and build tools at 20.3.43, `npm audit` reports 16 moderate findings in development dependencies and no high or critical findings. `npm audit --omit=dev` reports no findings. These results are time-dependent and do not replace an audit of the compiled application, native dependencies, signing or release inputs.
