# Kleroi and Arabic parts — experimental mobile integration

The Tools panel displays the available kleroi and Regolo essential or Abu
Mashar parts for the current calculated chart and selected house system. The
list uses the shared `astrological-functions` Studio compatibility methods and
shows zodiac position and house where available. Formula names and descriptions
are currently those supplied by the Italian Regolo compatibility data.

The natal wheel can optionally show the available kleroi using the shared
renderer’s Studio mode, with all, principal (Tyche, Daimon, Basis, Ananke) or
planetary filters. It receives the existing calculated positions rather than
recomputing them; missing lots are omitted. Enabled aspect lines use the
renderer’s default lot orbs and the user's aspect settings. The overlay is
paused when a comparison is selected, in latitude view, and while the displayed
chart predates replaced ephemeris data. The setting is in memory only. The
open-font CI preview uses letter abbreviations (Ty, Da, Ba, An, Er, He, To,
Ni, Ne), not the original VirgoStars artwork.

From the Arabic-parts list, the user can select one formula and show the
experimental Studio projection on the natal or transit wheel. It passes the
shared Regolo formula and already computed positions to the shared renderer;
the wheel shifts its displayed planetary positions by the formula's offset and
draws the Studio arc. Planet and aspect lists continue to describe the
unprojected chart. The adapter checks that the displayed longitude agrees with
the formula's referenced point and handles Studio's MC and DAIMON spellings;
missing or inconsistent references do not activate a projection. Kleroi,
dodecatemoria and fixed-star overlays are suspended while the projection is
active and resume afterwards. The selection is session-only, follows the
selected house where the same formula remains available, and is suspended for
synastry or an outdated chart. A changed chart clears the selection.
Moon-dependent formulas are
selectable only while the corresponding local moon calculation is available.
Synthetic unit and browser tests do not establish scientific or device parity.

The input chart requires an explicit instant, Ascendant and Sun/Moon positions;
the existing local archive and temporary chart flows require an instant, while
the read-only account summaries cannot currently be opened as charts. The
profile's `VIRGOSTARS_LEGACY_V1` day/night choice uses Sun longitude relative
to the Ascendant, not a measured solar altitude or computed sunrise. It is a
Studio compatibility convention and may differ from other sect methods.
Missing optional planets omit the affected kleroi. The Arabic parts require
the seven traditional planets plus Tyche and Daimon; if those facts are missing,
the kleroi that can be computed remain visible and the parts are unavailable.

The two formulas requiring a preceding new moon are omitted until the user
requests its calculation. The local default VirgoStars-Ephemeris provider
supplies apparent geocentric Sun/Moon longitudes and rates to the shared
`VirgoStars-Event-Ephemeris` candidate generator pinned in `Cargo.toml`. It
searches the preceding 35 days in six-hour steps and returns the midpoint of a
bracket at most one second wide; this bracket width is **not** an accuracy
guarantee. UTC is treated as UT1 by the existing provider, and the provider's
TDB-day rates are used for the generator's direction checks. Coverage, time
policy and the externally supplied DE441 data can make the search unavailable;
the optional Swiss provider is not supported by this command. No fallback or
guessed lunar longitude is used.

One search runs at a time on a native worker. The provider lock is held through
the search so an ephemeris replacement cannot mix data. The in-memory result is
associated with the current chart and discarded on chart change or data
replacement; late responses are ignored. The ephemeris importer is disabled
during the search. Changing the selected house recomputes the list using the
same lunar result. No additional chart data is persisted by this list.

On 28 November 2026 a local test with an externally supplied DE441 slice
compared the January 6, February 5 and March 6, 2000 new moons against the
[NASA GSFC minute-rounded UT table](https://eclipse.gsfc.nasa.gov/phase/phases1901.html).
The absolute differences were 21.6, 15.9 and 17.5 seconds respectively; the
test tolerance was 10 minutes. These three dates are limited evidence, not a
precision claim for the full supported time range or for other data sources.

The shared methods and mobile adapters have synthetic compatibility tests;
these do not independently validate astronomy, physical-device behavior or
distribution rights. No catalogue, ephemeris or interpretation is bundled.
