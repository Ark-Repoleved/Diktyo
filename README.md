# ΔΙΚΤΥΟ (diktyo)

English | [繁體中文](README.zh-TW.md)

The name is short for the Greek ΔΙΚΤΥΟΝ ΟΥΡΑΝΟΥ ("Skynet"); ΔΙΚΤΥΟ means "net".

A global situation dashboard built on official and other large, stable data sources. It is a slimmed-down
Rust rewrite based on [World Monitor](https://github.com/koala73/worldmonitor).
**This is an unofficial project and is not affiliated with World Monitor or its author.** The name
"World Monitor" belongs to its author and is used here only to credit the original.

Only **government agencies, intergovernmental organisations and large, stable sources** are kept. Apart
from UCDP, none of them needs an API key. Everything compiles into a single executable:
scheduled fetching → normalisation → in-memory and on-disk cache → REST API + built-in web map.

The original project has about 2 million lines of TypeScript and 1,430 source hosts; this version has about
4,000 lines of Rust and 21 sources.

## Interface

- **Overview bar**: one cell each for natural hazards, security, cyber and economy. The first three show the
  number of severe or critical events (for cyber, newly exploited vulnerabilities in the past 7 days), the
  spread across severity levels, and the single most important item. The economy cell shows EUR/USD and the
  US and euro area policy rates. Clicking a cell switches the map layer and the side panel to that topic.
- **Map**: drawn from embedded Natural Earth borders, so no tile server is needed. Solid dots are natural
  hazards, rings are security events and squares are internet outages and routing drops (IODA, RIPE NCC),
  placed at the centre of the country; colour and size both show severity. Countries at US travel advisory
  level 3 or 4 are shaded. The interface itself uses no
  colour, so colour on screen always means data.
- **Live cues, each tied to data**: the shaded area is where it is night right now, with the day/night line
  recomputed every minute; events from the past 6 hours send out a ripple; items that arrive while the page
  is open are tagged "New" for 15 minutes; the header shows UTC, local time and seconds since the last sync.
- **Country view**: click a country to see, in the side panel, its US and UK travel advisories, hazard and
  security events inside its borders, internet outages, economic and humanitarian indicators, and headlines
  that name it. Headlines are matched on English country names, so some may be missed or mismatched.
- **Filters on the map**: layers (hazards, security, internet, advisories), minimum severity and time range (24 hours, 7 days, 30 days, all). The time
  range also applies to the overview counts and the lists.
- **Selecting an event**: click a dot or a list row to open its details with coordinates and UTC time; a
  bracket marks the selected dot. The cursor's coordinates show in the map corner.
- **Brief**: items rated elevated or above from every source in one list. Within each severity level,
  sources take turns, up to 3 items each.
- **Language**: switch between Traditional Chinese and English in the top-right corner. The default follows
  the browser language; `?lang=zh` or `?lang=en` forces one. Text that comes from a source (USGS place
  names, news headlines) stays in its original language; generated text, country names and currency names
  follow the chosen language.
- **Night and day themes**: dark by default, with a light theme one click away in the top-right corner
  (`?theme=light` or `?theme=dark` forces one). The choice is remembered in the browser.
- **Type**: Sofia Sans for text, Sofia Sans Extra Condensed for the brand and large figures.

Severity has five levels (info, advisory, elevated, severe, critical), converted from each source's own
scale to make filtering and sorting easier. Levels are only roughly comparable across sources. So that the
overview reflects the global picture, US weather alerts and cyber sources are deliberately rated one level
lower (for example, a CVSS critical vulnerability counts only as "elevated" until it is known to be exploited).

## Download

Download the file for your platform from the GitHub Releases page:

| Platform | File |
|---|---|
| Linux x64 | `diktyo-<version>-linux-x64.tar.gz` |
| Linux arm64 | `diktyo-<version>-linux-arm64.tar.gz` |
| Windows x64 | `diktyo-<version>-windows-x64.zip` |

Each one is a single executable with nothing else to install. The Linux builds are statically linked and
run on any distribution.

**Linux**

```bash
tar xzf diktyo-0.1.0-linux-arm64.tar.gz
cd diktyo-0.1.0-linux-arm64
./diktyo --once
./diktyo
```

**Windows** (run it from PowerShell or Command Prompt rather than double-clicking it)

```powershell
Expand-Archive diktyo-0.1.0-windows-x64.zip
cd diktyo-0.1.0-windows-x64\diktyo-0.1.0-windows-x64
.\diktyo.exe --once
$env:DIKTYO_USER_AGENT = "diktyo/0.1 (you@example.com)"
.\diktyo.exe
```

Once it is running, open <http://127.0.0.1:8080/> in a browser. Press Ctrl+C to stop it.

The Windows build is not code-signed, so SmartScreen may show "Windows protected your PC" the first time.
After confirming the file came from your own GitHub Release and its SHA-256 matches the `.sha256` file,
choose "More info" → "Run anyway".
By default it only listens on this computer (127.0.0.1), so the firewall does not ask. If you set
`DIKTYO_BIND` to `0.0.0.0:8080`, Windows Firewall will ask whether to allow it.

## Build from source

```bash
cargo build --release
DIKTYO_USER_AGENT="diktyo/0.1 (you@example.com)" ./target/release/diktyo
# then open http://127.0.0.1:8080/
```

First check that each source can be reached from your network:

```bash
./target/release/diktyo --once   # fetch every source once and list the results
./target/release/diktyo --list   # list the sources
cargo test                       # parser unit tests
```

| Environment variable | Default | Description |
|---|---|---|
| `DIKTYO_BIND` | `127.0.0.1:8080` | Listen address. To serve others, put a reverse proxy with access control in front |
| `DIKTYO_DATA_DIR` | `./data` | On-disk cache directory; `none` keeps everything in memory |
| `DIKTYO_USER_AGENT` | built-in string | User-Agent for outgoing requests. NOAA asks for contact details |
| `DIKTYO_DISABLE` | empty | Comma-separated source ids to turn off |
| `DIKTYO_NO_FETCH` | empty | Set to `1` to fetch nothing and serve only the on-disk cache |
| `UCDP_ACCESS_TOKEN` | empty | UCDP access token. Without it, `ucdp_events` shows as "key not set" and the other sources are unaffected |

Any of these can also go in a `.env` file next to the executable or in the current directory, one
`KEY=VALUE` per line; lines starting with `#` are comments. A variable already set in the system wins over
the file. The log names the file it read and how many variables it set, never their values. `.env` is in
`.gitignore`, so a token kept there is not committed by accident.

```
UCDP_ACCESS_TOKEN=your-token
DIKTYO_BIND=127.0.0.1:8080
```

## Data sources

| id | Topic | Publisher | Content | Interval |
|---|---|---|---|---|
| `usgs_earthquakes` | Hazards | U.S. Geological Survey | Earthquakes M4.5+ in the past 7 days | 5 min |
| `gdacs` | Hazards | GDACS (UN / European Commission) | Orange and red disaster alerts | 15 min |
| `nasa_eonet` | Hazards | NASA EONET | Ongoing wildfires, storms, volcanoes and more | 30 min |
| `noaa_nws_alerts` | Hazards | US National Weather Service | Severe and extreme weather alerts | 10 min |
| `smithsonian_gvp` | Hazards | Smithsonian Global Volcanism Program / USGS | Weekly volcanic activity report | 6 h |
| `advisories_us` | Security | US Department of State | Travel advisories (levels 1–4) | 1 h |
| `advisories_uk` | Security | UK Foreign, Commonwealth & Development Office | Recent travel advice updates (no levels) | 1 h |
| `taiwan_mnd` | Security | Ministry of National Defense, R.O.C. (Taiwan) | Daily PLA aircraft and ship counts around Taiwan | 1 h |
| `unhcr_displacement` | Security | UNHCR | Displaced and hosted populations by country (annual) | 1 day |
| `usni_fleet` | Security | USNI News (independent) | Weekly US Navy capital ship deployments, region-level only | 6 h |
| `ucdp_events` | Security | Uppsala Conflict Data Program | Armed conflict events from the latest monthly candidate release (needs token) | 1 day |
| `worldbank` | Economy | World Bank | GDP growth, inflation, unemployment, energy import dependence, renewable share | 1 day |
| `imf_weo` | Economy | International Monetary Fund | Current and next-year forecasts for growth, inflation, debt, current account | 1 day |
| `ecb_fx` | Economy | European Central Bank | Euro reference exchange rates | 6 h |
| `bis_policy_rates` | Economy | Bank for International Settlements | Central bank policy rates for 20 economies | 12 h |
| `ember_electricity` | Economy | Ember (energy think tank) | Latest monthly electricity generation mix by country (bulk CSV) | 1 day |
| `cisa_kev` | Cyber | US CISA | Latest additions to the Known Exploited Vulnerabilities catalog | 1 h |
| `nist_nvd` | Cyber | US NIST | CVSS critical vulnerabilities from the past 7 days | 2 h |
| `ioda_outages` | Cyber | IODA, Georgia Institute of Technology | Internet outages by country in the past 24 hours | 30 min |
| `ripe_routing` | Cyber | RIPE NCC | Drop in visible IPv4 prefixes versus a 7-day baseline for 36 countries | 1 h |
| `news_wires` | News | Reuters, AP, BBC, DW, France 24, UN News | Headlines and links only (no article text) | 10 min |

Notes:

- Sources that are not government or intergovernmental bodies: `ioda_outages`, `ucdp_events` (academic),
  `usni_fleet`, `ember_electricity`, `ripe_routing` (nonprofit) and `news_wires` (media).
  Turn off any you don't want with `DIKTYO_DISABLE=id1,id2`.
- `usni_fleet` parses USNI's weekly fleet tracker article. The US Navy does not publish live ship positions,
  and the report only names sea areas or ports, so each map marker sits at the centre of that region.
  Headings that don't match a known region are kept off the map and listed in the source's `unmapped_regions`.
- The token for `ucdp_events` is requested from UCDP by email (it is free); see
  <https://ucdp.uu.se/apidocs/>. A draft email is in `docs/ucdp-token-request.md`.
- `ember_electricity` downloads the whole global CSV (a large file), so it is fetched only once a day.
  Ember's API needs a registered key and is not used here.
- Reuters and AP have no public RSS feeds. As in the original project, they are fetched through Google News
  `site:` searches, so their links go through Google News first.
- `taiwan_mnd` parses the ministry's public web pages (there is no API); if the layout changes,
  `src/sources/mnd.rs` will need updating. Its map marker sits in the middle of the Taiwan Strait as an
  indicator only, not as an event location.

### Official sources not included in this version

| Source | Reason |
|---|---|
| FRED, US EIA, GIE AGSI+ gas storage, NASA FIRMS | Need a free registered API key |
| Cloudflare Radar outages | Needs an API token |
| Australian Smartraveller travel advisories | The site does not respond to requests from programs, only to browsers |
| The original project's ~990 news RSS feeds, Telegram, X, live streams, prediction markets, AIS / ADS-B | Not official or large, stable sources |
| Country instability index (CII), AI summaries, accounts and paid features, MCP, desktop app | Outside the scope of this rewrite |

## API

| Path | Description |
|---|---|
| `GET /api/health` | Status of each source (`ok` / `stale` / `error` / `pending` / `disabled`), last update time and error message |
| `GET /api/events` | Map events. Parameters: `domain`, `source`, `min_severity` (0–4), `since_hours`, `limit` |
| `GET /api/events.geojson` | Same as above, as a GeoJSON FeatureCollection |
| `GET /api/indicators` | Country-level indicators. Parameters: `source`, `id`, `country` |
| `GET /api/items` | Entries without coordinates (advisories, vulnerabilities, news). Parameters: `domain`, `source`, `min_severity`, `limit` |
| `GET /api/source/{id}` | The full cached content of one source |

`domain` is one of `natural`, `security`, `economy`, `cyber`, `news`.
Severity is each source's own scale converted to 0–4 for filtering; it is not directly comparable across sources.
Titles that the server generates are in English, and the matching structured fields are in each record's
`extra` object; indicators carry both `label` (Chinese) and `label_en`.

## How it works

- Each source runs as its own background task on its own interval; failures back off exponentially (up to 15 minutes).
- When a fetch fails, **the last good data is kept** and marked `stale` instead of being replaced with an empty result.
- Every successful fetch is written to `DIKTYO_DATA_DIR`, so data is available immediately after a restart.
- One broken source does not affect the others; status for all of them is in `/api/health` and the dashboard's Sources tab.

## Adding a source

1. Add a module under `src/sources/`: a pure `parse(...) -> Result<Payload>` function (with unit tests) plus an `impl Source`.
2. Register it in `registry()` in `src/sources/mod.rs`.
3. Add its short name and any generated-title formatting to `web/index.html` if it should read well in both languages.

A source that needs a key can declare it in `requires_env` on its `SourceMeta`. When the variable is not set,
the source is shown as "key not set" and is never scheduled.

## Verification status

- The parsers have 29 unit tests, using sample data written by hand from each publisher's documented format.
- The development environment could not reach these publishers' servers, so **nothing has been tested end
  to end against the live endpoints yet**. Run `--once` first; if a source fails, the error says whether it
  was the connection, the HTTP status or the format.
- Lower confidence: `ioda_outages` and `ripe_routing` (response fields written from memory),
  `smithsonian_gvp` (feed URL and coordinate fields written from memory), `imf_weo` (uses the IMF SDMX 3.0
  API; query format taken from third-party guides), and `taiwan_mnd` and `usni_fleet` (web page parsing).
- The endpoints and fields for `usni_fleet`, `ember_electricity` and `ucdp_events` were ported from the
  original project's current code, so confidence in them is higher.

Licences and attribution are in [`NOTICE.md`](NOTICE.md).

## Build and release (GitHub Actions)

`.github/workflows/build.yml` runs only when started by hand. Open the Actions tab, choose **build**, press
**Run workflow** and enter a version number such as `v0.1.0`. The workflow:

1. runs the unit tests and clippy;
2. builds three versions on GitHub's native runners:
   - Linux x64 (`ubuntu-24.04`) and arm64 (`ubuntu-24.04-arm`): static musl executables;
   - Windows x64 (`windows-2025`): with the C runtime linked statically, so users don't need the Visual C++ Redistributable;
3. checks that each executable starts (and, on Linux, that it is statically linked), packs it as `.tar.gz`
   (Linux) or `.zip` (Windows) with a SHA-256 checksum file, and uploads it as a workflow artifact.

4. creates a GitHub Release named after the version you entered, on the commit the workflow ran from, with the
   files for all three platforms.

Keep the version in step with `version` in `Cargo.toml`.
