# Fixed stars — experimental local list

**Android update, 1 December 2026:** the APK packages the Desktop-compatible
catalogue and DE441 base data; no catalogue picker is shown. Stars can be
enabled from the chart, filtered and selected by touch to open a detail
card with catalogue interpretations for matching contacts. The IPC bounds
interpretation data; text is displayed as text, not HTML. Synthetic Chromium
tests cover the interaction; the complete marker set and device verification
remain outstanding. The
manual-import description below records the earlier prototype.

The Tools panel accepts a user-supplied Desktop-compatible JSON catalogue with
schema `virgostars-desktop-stars/1`, then calculates a searchable list for the
current chart with the default VirgoStars-Ephemeris provider and a separately
supplied DE441 kernel. No star catalogue or ephemeris is bundled or downloaded.
The optional Swiss provider does not implement this command. Stellar
interpretations are not implemented by this list.

The native importer bounds the catalogue to 8 MiB and 2,048 records and
validates it before replacing the installed copy. A failed import preserves the
previous catalogue. The file is stored in app-private storage, not the encrypted
chart archive; catalogue interpretations are validated but are not returned to
the interface. The format and provenance of supplied data remain the user's
responsibility. A missing or invalid catalogue is reported without fallback.

The following is a fictional example of the Desktop-compatible UTF-8 JSON
structure, not a real stellar catalogue:

```json
{
  "schema": "virgostars-desktop-stars/1",
  "provenance": "fictional example",
  "stars": [{
    "id": 1, "name": "Example Star", "magnitude": 2.0,
    "epochTdbJd": 2451545.0, "raDeg": 40.0, "decDeg": 20.0,
    "pmRaMasYear": 1.0, "pmDecMasYear": 1.0,
    "parallaxMas": 10.0, "radialVelocityKmS": 0.0
  }]
}
```

For an approximate ecliptic entry, omit the six equatorial, motion, parallax
and radial-velocity fields, and provide `approximateEcliptic` with numeric
`longitudeDeg` and `latitudeDeg`, plus the reference `epochTdbJd`. Magnitude may
be `null`; `constellation` is optional. The example is for format testing only.

Positions with only approximate ecliptic input, or where solar deflection was
omitted because of occultation, are marked approximate. The list displays at
most 100 matches and reports omitted calculation results. It shows the sign,
position within the sign and house in the selected natal house system. Expanded
details retain the provider's ecliptic longitude and latitude, magnitude and
true altitude; azimuth is displayed north through east, converted from the
native south-through-west convention. Missing houses or horizon coordinates
are shown as unavailable, not estimated. The optional maximum magnitude includes
the boundary and has a separate switch for unknown values; filters last only for
the current session. Changing the chart or
successfully replacing calculation data invalidates the previous result.

After calculation, the user can opt to show the first 32 matching stars as
markers on the natal wheel. Search and magnitude filters select the set; the
list reports its larger limit separately. The shared renderer can displace
markers to reduce overlaps while retaining the calculated longitude. Markers
are suspended in transit, synastry and latitude views and reappear when the
natal wheel returns. A new chart, ephemeris update or successful catalogue
replacement removes the old positions until recalculation. No hover labels,
interpretations or comparison-chart stellar contacts are implied. Synthetic browser
screenshots were checked; real-device rendering and numerical accuracy remain
unverified.

The expanded natal list can show conjunctions to visible natal points and
AS/DS/MC/IC contacts, using the explicitly named Studio compatibility profile
from the shared functions library. Longitude and axis orbs are independent,
default to 1°, accept 0–15° and are session-only; zero disables that kind of
contact. The contact-only filter also applies to wheel markers. Stars with
missing horizon coordinates report contacts unavailable and are excluded by
that filter. The method uses strict orb boundaries and the native azimuth is
converted from south-through-west to north-through-east. Axis labels reproduce
Studio's legacy azimuth convention and can be misleading for circumpolar stars;
they are not an independent astronomical validation. Markers remain at their
physical stellar longitude. An optional analysis also matches the star against
the calculated dodecatemoria of visible traditional planets, using the same
longitude orb. It shows these separately from ordinary natal conjunctions and
includes them in the contact-only filter. The selected planet is shared with
the wheel's dodecatemoria selector; the analysis and drawing can be toggled
independently. Hidden or unavailable selections reset to all visible planets.
This analysis does not calculate axis contacts from projected planets or move
stellar markers.
After replacing DE441, USNO or Chiron data, an open chart is marked as old and
must be recalculated before calculating stars. Replacing just the star
catalogue invalidates its list without marking the underlying chart old.

Tests include fictional catalogues, a synthetic Chromium interaction test and a
local real-DE441 calculation of one fictional star with two observer locations.
They do not certify astronomical accuracy, catalogue rights, iOS on-device
behavior or Android hardware behavior. See the provider and data limitations in
[EPHEMERIS_INTEGRATION.md](EPHEMERIS_INTEGRATION.md).

On 28 November 2026, local synthetic mobile contract tests exercised the
Studio-profile azimuth conversion, strict boundaries, disabled orbs, visible
points and missing data. A Chromium fixture also exercised the contact-only
filter and zero-orb controls. These checks are not physical-device or
independent astronomical validation.
The optional dodecatemoria contacts also have local synthetic tests for point
visibility, selected planet, disabled orbs and missing horizon data. A
Chromium fixture checked a projection-only match, filtering and synchronization
of the selection with the wheel; this is not a physical-device test.
