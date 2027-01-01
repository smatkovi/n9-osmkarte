# OSM Karte – OpenStreetMap for the Nokia N9

Map, search, places with opening hours, routes and turn-by-turn navigation
for MeeGo Harmattan (N9/N950), from public OpenStreetMap services only: no
account, no own server.

![icon](icons/icon-80.png)

## What it does

* **Map**: OpenStreetMap or OpenTopoMap (hiking: contours, paths) raster
  tiles, own slippy map in QML (after the map in Fahrplan AT / wegfinder),
  pinch and double-tap zoom, own position with accuracy and direction.
* **Search** as you type (Photon) or with Nominatim, biased to where you
  are; favourites and recent places.
* **Search by category**: tap one of the buttons under the search field
  (supermarket, bakery, restaurant, pharmacy, cash machine, toilets, fuel,
  hut, station, ... – 48 in all) or just type it: "Supermarkt",
  "Geldautomat", "klo", "Apotheke offen" (only places open now),
  "superm..." while typing. The nearest places come first with address and
  open/closed; "Karte" shows all of them on the map, and a place picked
  from the list keeps the others around it.
* **Places on the map** from zoom 16: restaurants/cafés/bars, shops,
  accommodation and huts, useful things (pharmacy, toilets, drinking water,
  cash machine, fuel), sights – each group can be switched off. The rim shows
  whether a place is **open now**; tapping it shows the **opening hours** in
  German, "open until 18:00" / "closed, opens Mon 08:00", phone, website,
  wheelchair access.
* **Routes** on foot, by bike and by car with distance, time, arrival, total
  ascent/descent and an **elevation profile**. Start and destination are
  chosen in the route panel ("Von" / "Nach", or "Route planen" in the menu):
  own position, search, or **on the map** (move the map under the pin or tap
  the spot; the point gets a street name by reverse geocoding). Long-press on
  the map or a place still offers "Route hierher" / "Von hier".
* **Public transport** ("Öffis" in the route panel): connections with
  walking to and from the stops, changes, platforms, the line colours of the
  operator and live delays where they are published; leave now or leave /
  arrive at a chosen time, earlier / later connections, every leg with its
  stops in "Details", the legs drawn on the map in their line colours.
  "Abfahrten" in the panel of a stop or station shows its next departures.
  From [Transitous](https://transitous.org), the community's free routing
  over the open timetables of most countries (no account, no own server).
* **Public transport without network**: an offline area can store its
  timetable ("Fahrplan" on the "Offline-Gebiete" page: the feeds serving
  the area, found through Transitous, with their size; Sweden needs a free
  Trafiklab key). The phone downloads the GTFS feed once, keeps only what
  runs in the area for the next 8 weeks and searches connections and
  departures itself – Vienna (VOR + ÖBB, 132 MB download) becomes 21 MB,
  a search takes half a second on a PC. Used automatically without network
  or always ("Nur Fahrplan am Telefon" in the settings).
* **Navigation** with a driving view laid out like Nokia Drive on the N9:
  turn bar with arrow and distance, the map turning with the direction of
  travel and tilted (2D/3D in its menu), remaining distance and speed at the
  bottom, arrival time and metres still to climb above them. The zoom
  follows the speed, with its own steps for bike, foot and car. Tap the map
  for the normal map, tap the turn bar to hear the hint again. Short
  vibration before turns, new route when you leave it, screen stays on.
* **Spoken turn hints** in German or English, recorded in advance (109
  sentences each), so they work offline. "Route vorführen" in the menu rides
  along a planned route without GPS.
* **Offline areas**: load a city (search it, "Offline laden" in the place
  panel – the outline comes from the search) or the visible map. Stored are
  map tiles up to zoom 16, restaurants/shops/... with all their tags
  (opening hours, phone, website) and an index of their names, so without
  network the map, the places with "open now", their details and a search by
  name still work. Kept in `~/.local/share/osmkarte/offline` until deleted
  on the "Offline-Gebiete" page; emptying the cache leaves them alone.
* **Routes without network** on foot and by bike, computed on the phone:
  an offline area also stores BRouter's street data (the area plus 3 km
  around it; all of Vienna is 72 cells, 3 MB) and the app searches it with
  a Rust port of BRouter's routing (see below) and BRouter's own profiles
  (hiking-mountain, trekking) – with elevation, ascent and profile. Used
  automatically when there is no network or the servers fail, or always
  ("Auf dem Telefon" in the settings).

## Offline areas in detail

* Tiles only up to **zoom 16**: the
  [OSM tile usage policy](https://operations.osmfoundation.org/policies/tiles/)
  forbids downloading significant areas at zoom 17+ for offline use. Closer
  in, the map shows the zoom-16 tile enlarged (Karte.qml falls back to the
  nearest coarser tile whenever a tile cannot be had). Zoom 8–16, at most
  6000 tiles per area – big cities get zoom 15. Downloads share the map's
  limit of two connections to the tile server.
* Places come from Overpass in blocks of 5×5 zoom-15 tiles (about 4 km) and
  are split into the same per-tile files the map uses. A full server is
  retried after 15, 30, 60 and 120 s; blocks that still fail are left out
  and "Fortsetzen" fetches only those (and tiles older than 30 days).
* Stored copies are renewed in place when you are online (tiles after 30
  days, places by the usual change check). Without any connection the tile
  server and the places answer from storage at once instead of waiting for
  each request to fail.
* Service commands: `offline_schaetzen`, `offline_laden` (runs in the
  background), `offline_stand`, `offline_abbrechen`, `offline_loeschen`
  (tiles another area also covers stay); see `dienst/src/offline.rs`.

## Routing on the phone in detail

* Data: BRouter's rd5 segment files (5°×5°, built weekly on brouter.de)
  are cut into cells of 1/32° (about 3.5 × 1.5 km at 50°N). Only the cells
  an area needs are fetched, with HTTP range requests (one request per row
  of cells), and kept as `wege/<x>_<y>.zelle` – the blob exactly as in the
  rd5. `lookups.dat` and the profiles are stored beside them (fallback
  compiled in, `dienst/brouter-profile/`).
* `dienst/src/brouter/` ports from BRouter (MIT): the bit decoding of a
  cell (DirectWeaver: nodes, elevation, tags, transfer points, turn
  restrictions), the profile language (.brf, evaluated in f32 like
  BRouter, cached per tag set and direction), and the costing of StdPath
  (cost factor per metre, turn cost by angle, elevation buffers with
  up/downhill cost, initial cost on class changes, node costs, turn
  restrictions) and the link-based search with BRouter's dominance rule.
* The search is an A* with the straight-line distance weighted 1.3:
  across Vienna (15 km) it gives brouter.de's route (14 298 m against
  14 299 m on foot, same time) while visiting 59 000 links instead of
  726 000 with weight 1 – about 0.2 s on a PC; on the N9 seconds.
  Not ported: the car profile's kinematic model (by car the app needs the
  network), BRouter's voice hint logic (turn hints here come from the
  angle at junctions), roundabout exits.

## Timetables on the phone in detail

* `dienst/src/fahrplan.rs`: the GTFS zip is read as a stream (stops of the
  area plus 2 km, their trips, calendar and calendar_dates for 60 days).
  Equal trips on different days are merged (a day bitmask per trip),
  times are stored in 10 s steps as u16, stops as u16: Vienna has 100 000
  trips, 1.7 million connections, 21 MB.
* The search is the Connection Scan Algorithm (all connections of the day
  sorted by departure, scanned once from the wanted time; yesterday's trips
  after midnight and tomorrow's included), walking up to 1.2 km to the
  first and from the last stop, changes with 2 minutes and walks of up to
  350 m between stops. Five connections by searching again after each
  one's first departure; "arrive by" searches forward from three hours
  before. Walks are drawn along the streets when the area has street data.
  It finds the earliest arrival: on awkward cross-town trips it may take a
  change more than an online planner would.
* GTFS times are the operator's local time; European zones are converted
  with EU summer time rules, others with the phone's offset.

## Categories in detail

`dienst/src/rubrik.rs` holds the categories: each one a set of OSM tags
(`shop=supermarket`; `highway=bus_stop` or `railway=tram_stop`; ...) and
the words that mean it in German, English and a little Swedish. Umlauts
and accents are folded, so "Baeckerei", "Backerei" and "Bäckerei" are the
same; "in der Nähe", "nächste" and the like are ignored, "offen" /
"geöffnet" keeps only places open now.

The places come from two sources asked at once:

* **Overpass** around the search point, 2 km, then 10 km, then 50 km until
  enough are found. Its answer has the opening hours, so the list shows
  open/closed and "offen" can filter.
* **Photon**'s category filter (`include=osm.shop.supermarket`), 3, 30 and
  120 km: under a second and seldom busy, but without opening hours (they
  come when a place is tapped) and only places with a name or an address.

Overpass wins when it answers within 6 seconds, otherwise Photon's list is
shown. While a word is still being typed only Photon is asked, so half
words do not take Overpass's two slots per address. Without network the
places stored on the phone (map cache and offline areas, 15 km around) are
searched; they hold eating and drinking, shops, accommodation and the
useful things, not stations or doctors.

## Servers (all public, choose in the settings)

| What | Default | Alternatives |
|---|---|---|
| Routes | **Automatic** (on the phone without network, in offline areas): BRouter (brouter.de; profiles hiking-mountain on foot, trekking by bike – exact elevation), Valhalla when BRouter does not answer; by car Valhalla | BRouter, Valhalla (FOSSGIS, `use_hills`, German instructions), OSRM (FOSSGIS, fast, no elevation) |
| Public transport | Transitous (api.transitous.org, MOTIS) | the stored timetable (GTFS copies from api.transitous.org/gtfs, Trafiklab for Sweden) |
| Search | Photon (komoot) | Nominatim |
| Categories | Overpass and Photon at once, the stored places without network | |
| Places | Overpass, **all servers in turn** (overpass-api.de, kumi.systems, private.coffee, mail.ru) | one fixed server |
| Tiles | tile.openstreetmap.org | tile.opentopomap.org |

The public Overpass servers are often busy. So a server that failed is
skipped for 10 minutes, places are fetched per ~1 km tile (two at a time)
and **kept until the cache is emptied**; after 1/7/30 days (setting) a
stored tile is checked with a tiny count query for changes since then
(Overpass `newer`) and only reloaded when something changed. Deleted places
are not seen by that check; they go at the next full reload.

## How it is built

    ┌───────────────────────────────┐
    │ UI: Qt 4.7, QML 1, Harmattan  │  drawn by the GPU (SGX530, "meego"
    │ components                    │  graphics system, OpenGL ES 2)
    └──────────────┬────────────────┘
                   │ stdin/stdout, one line per request (meego/src/Dienst.h)
    ┌──────────────┴────────────────┐
    │ osm-dienst (Rust, static)     │  search, routes, places, opening hours,
    │                               │  tile cache server on 127.0.0.1
    └───────────────────────────────┘

* The N9's own TLS (OpenSSL 0.9.8) cannot reach today's servers: everything
  goes through **osm-dienst**, a static Rust binary with its own OpenSSL and
  CA bundle (structure taken over from wegfinder).
* osm-dienst is built for the Cortex-A8 with **hard-float and NEON**
  (`armv7-unknown-linux-musleabihf`, `-C target-cpu=cortex-a8`): it links
  nothing of the phone's, so the system's softfp ABI does not matter.
* Everything that computes runs there: thinning lines (Douglas–Peucker, with
  every turn kept), elevation resampling and ascent with a 3 m hysteresis,
  opening-hours evaluation, the German texts for BRouter/OSRM turns. QML only
  draws and follows the position along the route once a second.
* Tiles: once over the network, 30 days on the phone, two downloads at a
  time; "sparsam" fetches one zoom level lower (a quarter of the data).

## Building

    tools/build-meego.sh        # Rust service + Qt UI -> build/meego/
    tools/build-deb.sh          # -> build/osmkarte_<version>_armel.deb
    tools/make-arrows.py        # turn pictures, only after changing them
    tools/make-voice.py         # spoken hints (piper-tts), ditto
    (cd dienst && cargo test)   # service tests
    tools/probe.sh 'js:...' warte:3000 bild:/tmp/a.png   # PC preview

Needs the QtSDK (MADDE, Harmattan sysroot, desktop Qt 4.8 for the preview)
and Rust with the musl cross toolchains (`tools/toolchain.sh`).

GPS check on the phone: `/opt/osmkarte/bin/osmkarte --gps-test`.

## Data

Turn pictures: own drawings. If Nokia Drive is installed on the phone, the
driving view shows Drive's pictures from there; they are not part of this
repository or the package. Voices: Piper "Thorsten" (CC0) and "Kristin"
(public domain LibriVox recordings).

© OpenStreetMap contributors (ODbL). Tiles: OpenStreetMap, OpenTopoMap
(CC-BY-SA). Search: Photon, Nominatim. Routes: BRouter, Valhalla and OSRM
(FOSSGIS servers). Places: Overpass API. Public transport: Transitous
(timetables of the operators, see transitous.org for the sources and their
licences).

## License

GPL-3.0 (parts from wegfinder). `dienst/src/brouter/` is ported from
BRouter (MIT licence, Copyright (c) 2019 BRouter contributors).
