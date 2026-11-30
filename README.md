# VirgoStars Mobile

**Android-first, iOS-ready mobile companion to [VirgoStars Desktop](https://github.com/Cesare-ml/virgostars-desktop).**

Experimental open-source client built with **Angular 20 + TypeScript + Tauri 2 + Rust**. This repository is a **bootstrap prototype**, not a released or production-ready astrology app.

- **Android:** first supported development target.
- **iOS:** macOS GitHub Actions compiles simulator previews; a separate workflow generates an **unsigned real-iPhone IPA for Sideloadly**, without Apple Developer credentials. iPhone installation/device testing and signed/TestFlight distribution require separate validation. See [iOS build guide](docs/IOS.md).
- **Offline-first goal:** Android has an experimental device-only encrypted chart archive; profiles and conflict-safe synchronization are planned.
- **Present functionality:** responsive Italian/English shell, experimental native VirgoStars-Ephemeris calculation and an Android encrypted archive. The default build needs externally supplied DE441 data; without it the provider is unavailable. The calculated chart is displayed with the shared renderer and locally staged private VirgoStars glyphs; remaining graphics use locally generated synthetic placeholders; login and sync are not integrated.

[VirgoStars-Ephemeris setup and limitations](docs/EPHEMERIS_INTEGRATION.md). [Experimental local Swiss provider and limitations](docs/SWISS_LOCAL_PROTOTYPE.md). [Offline place catalog and attribution](docs/GEONAMES_CATALOG.md). [Chart symbols and font licenses](docs/CHART_SYMBOLS.md).

Android place search uses the same offline SQLite catalog as VirgoStars Desktop, including its country and time-zone fields. On first search the packaged database is verified and copied into private device storage; coordinates and IANA time zone remain editable. The catalog must be staged locally before a build; see [desktop city catalog](docs/DESKTOP_CITIES.md).

In **Options → DE441 ephemeris data**, import or update a compatible classic DE441 file, the USNO ΔT tables and a compatible Chiron SPK. Select both required USNO files together; the predictions file is optional. These data are obtained separately, validated and installed locally; none is supplied or downloaded by the app.

After an ephemeris-data replacement, an already open chart keeps its previous positions and is marked for recalculation. Recalculate it before opening a comparison or calculating fixed stars; a failed recalculation keeps the previous chart. Saved chart inputs remain in the archive. Replacing only a fixed-star catalogue does not require recalculating the chart.

The experimental Tools panel can import a user-supplied Desktop-compatible fixed-star catalogue and calculate a searchable list for the current chart. The list shows position details and Studio-profile natal conjunction and axis contacts, with separate orb controls, an optional contact filter and optional dodecatemoria conjunctions. The natal wheel can display up to the first 32 matching stars. No catalogue is bundled; the legacy axis convention has limitations for circumpolar stars. [Format and limitations](docs/FIXED_STARS.md).

Tools also offers an experimental list of Studio-compatible kleroi and Arabic parts. The natal wheel can show available kleroi by group, or a selected Arabic part as a Studio-style projection on the natal or transit wheel. The day/night choice uses Studio's Sun/Ascendant longitude convention; formulas requiring a preceding new moon appear after its optional local calculation succeeds. [Methods and limitations](docs/LOTS.md).

Tools can also import the separately obtained 2026-11-10 Studio event snapshot and open recorded synod phases as transit comparisons. The archive is not bundled, and its coverage is not certified. [Import, trust and limitations](docs/SYNODIC_TRANSITS.md).

On the chart, use the zoom controls to enlarge the wheel up to 300%, then scroll in either direction to explore it. Fit returns to the full wheel; planet selection remains available while zoomed.

The planets panel shows glyphs for each available body and sign, with position, house and provider source. Expand a body for longitude and latitude speeds, equatorial coordinates, distance and distance rate. Accessible labels follow the selected language; these are experimental provider values, not independently verified astronomical results.

Applicable natal aspect rows can show experimental A/S marks for applying or separating; unsupported motion, exact/stationary contacts and declination remain unmarked. The list does not claim that every listed aspect has a line on the wheel. Experimental comparison controls support an Android archived chart or current sky for transits and an archived chart for synastry. On iOS, temporary in-memory charts can also be compared. Synastry aspect and house-placement lists can reverse direction; the wheel retains its chart positions. A persistent iOS archive remains unimplemented.

On iOS the new-chart form calculates without saving. Tools can add up to 20 charts to a temporary in-memory list for reopening and comparison. These charts disappear when the app closes or reloads; they cannot be recovered or used as startup charts. They do not replace an encrypted iOS archive. The flow has been tested with a synthetic browser fixture, not on a physical iPhone.

The chart form accepts local times with optional seconds and milliseconds, and can use the current minute in the selected time zone. Beneath the wheel, the compact time controls move by minutes, hours, days, months or years while keeping the last drawn chart visible during recalculation. **Change chart location** accepts a place from the offline catalog or manual coordinates and an IANA time zone, with an explicit choice to keep the UTC instant or the local clock time. Check historical location and time-zone information independently. **Restore** returns to the last direct calculation or reopened chart. A failed navigation calculation keeps the previous chart. For a repeated local time, choose the first or second occurrence; a nonexistent time requires a different step. See the [Desktop 0.0.1 parity checkpoint](docs/DESKTOP_PARITY.md) for the remaining work.

The header's **Sky** button returns from a saved chart to the sky at the last sky location, and starts updates every 33 seconds. On the sky it pauses or resumes updates; the indicator is green when running and yellow when paused. Editing the chart, leaving its tab or backgrounding the app pauses updates. The current-sky startup starts live updates when possible.

The unified chart screen opens on the current sky or the selected startup chart and offers the wheel, latitudes, planets, aspects, elements and tools. Elements count the ten major planets by zodiac-sign element. New charts are created from the archive. The canvas supersamples screen density and zoom with bounded resolution and a transparent background. House system is configured in searchable Options; Placidus is the default. New installations use a light theme and the device language when Italian is supported, otherwise English; existing saved preferences are preserved.

In **Elements**, show the dodecatemoria of the available seven traditional planets with their zodiac positions and houses in the selected house system. The chart can also display all visible projections or one selected planet in natal and transit views; the overlay is suspended in synastry. The calculation uses the shared `astrological-functions` convention; unavailable planets and houses are not invented. These are experimental views awaiting physical-device and numerical validation.

Settings offer light/dark presentation, Italian/English, house system and aspect/point display and orbs. Android stores these non-personal preferences in app-private no-backup files, migrates available old WebView settings and warns if persistence fails. [Details and limitations](docs/PREFERENCES_PERSISTENCE.md).

Android users can save, search, update, reopen and delete chart inputs in a local encrypted archive. **Save** in the new-chart form stores the inputs before calculating; if saving fails, calculation does not proceed. Reopening recalculates the chart and therefore needs compatible ephemeris data. Choose the startup sky or a saved chart in Options. The navigator supports repeated stepping, calendar-field adjustments, confirmed update and saving a separate election chart. The archive is bound to this app installation and excluded from Android backup: uninstalling the app or losing its key makes it unrecoverable. It is experimental and has no account, synchronization, export or recovery. [Implementation and verification](docs/ARCHIVE_CORE_EXPERIMENT.md).

The experimental Android launcher shortcut **Tema del momento** opens a new
chart using the device time recorded when the shortcut starts, even if the app
was closed. Choose a place and save explicitly. Some devices can assign app
shortcuts to their own hardware gestures; availability is device-specific and
the app does not intercept system key combinations. Physical-device and iPhone
shortcut support remain unverified. On a launcher supporting app shortcuts,
long-press the app icon to find the action and, if offered, pin it to the home
screen. [Details](docs/NATIVE_ASTROLOGER_TOOLKIT.md).

Local builds require the sibling `astrological-assets` checkout. The build stages only individually hash-verified glyphs into ignored local build output under the existing private-use approval; this does not clear public redistribution of the resulting APK. See [chart assets and rights](docs/CHART_SYMBOLS.md).

## Idee e sviluppo delle funzioni native

- [Native Astrologer Toolkit — funzionalità, priorità e vincoli Android/iOS](docs/NATIVE_ASTROLOGER_TOOLKIT.md). Include cattura del momento, notifiche per transiti, widget lunari, calendario, biometria, diario vocale, sensori, condivisione, smartwatch, QR/NFC e feedback aptico. Le idee sono **pianificate**, non già implementate.

## Get started (Android)

Requirements: Node.js 22.12+ (or 24+), npm, Rust, Android Studio (SDK/NDK/platform tools), a compatible JDK and Rust Android target toolchains. Follow the [official Tauri mobile prerequisites](https://v2.tauri.app/start/prerequisites/) for your operating system.

```bash
git clone https://github.com/Cesare-ml/virgostars-mobile-app.git
cd virgostars-mobile-app
npm install
npm run check
npm run android:init
npm run android:dev
```

`npm run android:init` generates icons from the maintainer-supplied official PNG emblem and initializes the Android project (generated native project is ignored). Set `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME` as required by your toolchain. Launch an Android emulator or connect a device with USB debugging. To attempt an unsigned/local build later, use `npm run android:build`; Google Play publication requires separate signing and release work. No publication is automated.

For Angular-only browser development, run `npm run dev`. The native probe displays a browser-safe fallback when Tauri is unavailable.

For Android Studio Run on Windows ARM64, use the [Tauri-backed launch instructions](docs/ANDROID.md#android-studio-run--windows-arm64); opening the generated project alone does not start the required Tauri process.

## iOS builds via GitHub Actions

[Follow the iOS build guide](docs/IOS.md) to run the unsigned simulator build in **Actions → iOS / Build** or generate a **real-device, unsigned Sideloadly IPA** from [Actions → iPhone / IPA non firmato (Sideloadly)](https://github.com/Cesare-ml/virgostars-mobile-app/actions/workflows/ios-sideloadly.yml), without owning a Mac. Sideloadly signs the IPA locally on Windows using a personal Apple Account; this is a personal test path, not a distributable release. The separate signed IPA/TestFlight path requires Apple Developer membership, valid provisioning and explicit distribution-rights approval; no signed build, iPhone device test or public distribution has been verified yet. On a Mac with Xcode, `npm run ios:init` and `npm run ios:dev` remain available after providing the normal local assets. The generated Xcode project stays ignored.

## Architecture

```text
src/                       Angular mobile UI and state (offline-friendly shell)
src-tauri/                 Tauri 2 Rust mobile host / read-only IPC
contracts/                 Planned versioned adapters and DTOs
tests/                     Static bootstrap and safety checks
docs/                      Architecture, roadmap, privacy, Android setup
Upstream shared code:      VirgoStars-Ephemeris (Rust astronomy)
                           astrological-functions (astrological methods)
                           astrological-charts (chart rendering)
                           virgostars-desktop (compatible local-first contracts)
Future:                    owned-profile SQLite storage, secure key storage,
                           OAuth2/PKCE, versioned server sync and offline outbox
```

Do not copy production VirgoStars web/server code, private birth records, private assets or ephemeris kernels into this repository. The illustrative UI is not a horoscope or natal chart. Native application and online service require separate ownership and security boundaries.

## Project policy

- [Architecture](docs/ARCHITECTURE.md) · [Roadmap](docs/ROADMAP.md) · [Security and privacy](docs/SECURITY.md) · [Android setup](docs/ANDROID.md).
- [Agent/contributor rules](AGENTS.md) · [License](LICENSE) · [Attribution](NOTICE).
- The original source is offered under **CPAL-1.0** with the **Powered by VirgoStars** GUI attribution requirement. Third-party dependencies/assets retain their own licenses.
- **Only** scoped iOS build Actions are configured: unsigned simulator previews on PR/push, an unsigned real-iPhone IPA for personal Sideloadly installation, and a separately manually gated signed IPA/TestFlight path. No unattended store publication, embedded signing material or privileged backend secrets.
- `npm run check` runs contract tests, Angular compilation and chart-symbol verification. Android builds require a configured Android toolchain; local debug builds have been exercised on an emulator and a Pixel 8 Pro. This is not release validation.
