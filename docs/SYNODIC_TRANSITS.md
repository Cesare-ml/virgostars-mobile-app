# Recorded synodic transits — experimental

**Android update, 1 December 2026:** the recorded Desktop event snapshot is
packaged in the Android APK and extracted into app-private storage. The UI no
longer requests an event file. The import workflow described below is historical.

The chart's transit mode shows Studio-compatible recorded synod starts beneath
the wheel and transit navigation. Enabling transits calculates the current sky;
the time controls and synod choices change the transit while retaining the
radix. Selecting the active Transits or Synastry button again returns to the
radix. The panel shows, for
supported planets, recorded D1/R2/R3/D4 thresholds when the shared event reader
can establish their ordering and a later recorded cycle start. Choosing an
available instant calculates a transit comparison against the current chart at
the chart location; it does not change the natal chart. The panel queries the
transit instant.
Unavailable dates and phases are not interpolated. Results are in memory and
discarded on chart or comparison change. UTC display is rounded down to the
millisecond supplied by the Desktop-compatible adapter.

The app includes no event dataset. The user must supply the exact historical
Studio snapshot dated 2026-11-10 through the file picker. The import is limited
to 6 MiB, streamed in 64 KiB chunks to an app-private staging file, checked
against the Desktop-pinned SHA-256 and fully audited by the pinned
`VirgoStars-Event-Ephemeris` reader before replacement. A confirmed failed import
keeps the previous archive; if the final response is lost, replacement is
uncertain and the app clears the in-memory results. The hash authenticates the expected bytes, not their
scientific accuracy, complete coverage or rights. The separately licensed
snapshot has no mobile redistribution approval; no archive is downloaded,
bundled or published here.

Each on-demand query creates a verified app-private temporary snapshot using
the shared Rust reader, then deletes it when the reader closes. A process
interruption can leave a temporary snapshot in app-private storage. An
interrupted import's partial staging file is removed on the next app start.
Only one reader validation/query runs at a time. The default VirgoStars
provider is required for import and chart comparisons; the optional Swiss
configuration does not expose this integration. Paths, filenames and digests
are never accepted from the WebView. No event data or chart input is uploaded.

Synthetic Rust/TypeScript and Chromium checks exercise unavailable and invalid
input, phase selection, stale responses and failed replacement. A local test
with the separately supplied Studio snapshot verified import and retrieval of
a recorded Mars event; it is not independent numerical or full-coverage
validation. Android ARM64 compilation is not a device test. Physical-device
behavior, broad numerical checks, access to an authorized dataset and
distribution rights remain release gates.
