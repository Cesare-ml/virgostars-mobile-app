# Kleroi and Arabic parts — experimental mobile list

The Tools panel displays the available kleroi and Regolo essential or Abu
Mashar parts for the current calculated chart and selected house system. The
list uses the shared `astrological-functions` Studio compatibility methods and
shows zodiac position and house where available. Formula names and descriptions
are currently those supplied by the Italian Regolo compatibility data. This is
a list, not yet a kleroi or Arabic-parts wheel overlay.

The input chart requires an explicit instant, Ascendant and Sun/Moon positions;
the existing local archive and temporary chart flows require an instant, while
the read-only account summaries cannot currently be opened as charts. The
profile's `VIRGOSTARS_LEGACY_V1` day/night choice uses Sun longitude relative
to the Ascendant, not a measured solar altitude or computed sunrise. It is a
Studio compatibility convention and may differ from other sect methods.
Missing optional planets omit the affected kleroi. The Arabic parts require
the seven traditional planets plus Tyche and Daimon; if those facts are missing,
the kleroi that can be computed remain visible and the parts are unavailable.

Mobile currently does not supply a preceding new-moon longitude. Consequently
the two Regolo formulas needing that value are omitted, with an on-screen
notice; no lunar position is guessed. Changing the chart or house system
recomputes from the selected facts. When ephemeris data has been replaced and
the displayed chart is stale, recalculate before viewing these results.
No additional chart data is persisted by this list.

The shared methods and mobile adapters have synthetic compatibility tests;
these do not independently validate astronomy, physical-device behavior or
distribution rights. No catalogue, ephemeris or interpretation is bundled.
