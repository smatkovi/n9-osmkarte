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
* **Navigation**: next turn with arrow and distance, remaining distance and
  time, a short vibration before turns, new route when you leave it, screen
  stays on.

## Servers (all public, choose in the settings)

| What | Default | Alternatives |
|---|---|---|
| Routes | **Automatic**: BRouter (brouter.de; profiles hiking-mountain on foot, trekking by bike – exact elevation), Valhalla when BRouter does not answer; by car Valhalla | BRouter, Valhalla (FOSSGIS, `use_hills`, German instructions), OSRM (FOSSGIS, fast, no elevation) |
| Search | Photon (komoot) | Nominatim |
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
    (cd dienst && cargo test)   # service tests
    tools/probe.sh 'js:...' warte:3000 bild:/tmp/a.png   # PC preview

Needs the QtSDK (MADDE, Harmattan sysroot, desktop Qt 4.8 for the preview)
and Rust with the musl cross toolchains (`tools/toolchain.sh`).

GPS check on the phone: `/opt/osmkarte/bin/osmkarte --gps-test`.

## Data

© OpenStreetMap contributors (ODbL). Tiles: OpenStreetMap, OpenTopoMap
(CC-BY-SA). Search: Photon, Nominatim. Routes: BRouter, Valhalla and OSRM
(FOSSGIS servers). Places: Overpass API.

## License

GPL-3.0 (parts from wegfinder).
