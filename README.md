# Sector42

A Rust and WebAssembly first-person engine for the browser. The client uses
`wgpu` with WebGPU and a WebGL 2 fallback. **Relay Station** is a short
single-player time trial built into the engine. Cross the bridge, pass through
the gate and find all three floating energy cores. The station, surface
textures and sky are generated locally. Select **Drone hunt** to fight three
waves of flying sentries here, or use **Maps** to play on local Quake or
LibreQuake levels.

![Relay Station at dusk with an energy core above the bridge](docs/relay-station.jpg)

## Run locally

Install stable Rust with rustup, a system C toolchain, Make and Python 3.
From the repository root run

```sh
make serve
```

Open [localhost:3000](http://localhost:3000). Use
[localhost:3000/?webgl](http://localhost:3000/?webgl) to force WebGL 2.
WebGPU needs HTTPS or localhost. Set `HOST` and `PORT` to change the
development server binding.

- `make setup` installs the WASM target and the wasm-bindgen CLI version from
  Cargo.lock if needed. The first build can take several minutes.
- `make build` generates `web/pkg/`. Serve the entire `web/` directory over HTTP
  with the `application/wasm` MIME type.
- `make test` runs the Rust tests, including the course walkthrough, synthetic
  map imports and WGSL validation, then checks the WASM client.

## Controls

| Action | Keyboard and mouse |
| --- | --- |
| Start or resume | Click the viewport or press Enter |
| Move | W A S D |
| Look | Mouse, drag or arrow keys |
| Sprint | Hold left Shift |
| Jump or swim up | Space |
| Fire pulse rifle | Hold left mouse button or F |
| Restart | R |
| Pause | Esc |
| Rise or descend in free flight | Space or left Ctrl |

On touchscreens use the left stick to move and drag the view to turn.

## Play on Quake and LibreQuake maps

1. Open **Maps → Choose files** or drag files onto the viewport. The browser
   reads them locally and keeps the selected library until you reload.
   - **Quake** — select your local `id1/pak0.pak` and `id1/pak1.pak` together.
     A single PAK or BSP also works. A companion PAK supplies the palette
     when another archive only contains levels.
   - **LibreQuake** — choose a local [release ZIP](https://github.com/lavenderdotpet/LibreQuake/releases)
     or the extracted files. ZIP import reads only PAKs, BSPs and palette files.
2. Select **Start hunt**. The orange pointer tracks the nearest drone. Use cover
   when a drone flashes red. Three hits bring one down. Survive all nine.
3. After victory, **Next map** advances through the library. Press Esc and open
   **Maps** to select a different level at any time. Choose **Free flight**
   to inspect the world, or **Demo** to return to Relay Station.

Sector42 provides its own game rules, weapon, enemies and sound effects.
It reads static BSP world geometry, baked lighting, player collision hulls
and spawn markers. Campaign scripts, original actors, moving brush models,
doors, teleporters and multiplayer are outside this mode. Some areas that
depend on scripts can only be reached in free flight. Maps without collision
hulls open in free flight only.

### Import and test details

- BSP29 and modern BSP2, with up to 256 texture layers sampled at 128 × 128.
  Include `palette.lmp` or a PAK containing `gfx/palette.lmp` for the intended
  colors. Otherwise the client uses Sector42's own color ramps.
- ZIP32 with stored or deflate compression. The library accepts up to 256
  matching files, 192 MiB per file and 320 MiB total after extraction.
- Tested against the 52 standalone BSPs in LibreQuake v0.09-beta's server
  package. No game archives are included. To run the optional movement and
  automated combat test on a directory of playable BSPs, use

```sh
SECTOR42_MAPS=/absolute/path/to/maps cargo test -p sector42-client local_map_walkthrough -- --ignored --nocapture
```

## Docker

```sh
docker build -t sector42 .
docker run --rm -p 8080:8080 sector42
```

Visit [localhost:8080](http://localhost:8080). The build stage compiles the
client from source. The runtime serves static files with unprivileged nginx,
including precompressed WebAssembly. It needs no database, persistent volume
or game data.

## DigitalOcean App Platform

[.do/app.yaml](.do/app.yaml) points to `define42/Sector42` on `main`.
After merging, connect the repository to App Platform and create the app
from the spec. With an authenticated DigitalOcean CLI, the create command is

```sh
doctl apps create --spec .do/app.yaml
```

This provisions a paid instance. For an existing app, use
`doctl apps update APP_ID --spec .do/app.yaml` instead. The spec directs
root traffic to `game` on port 8080, checks `/index.html`, and enables
automatic redeploys on pushes to `main`.

## Source layout

- [crates/physics](crates/physics) implements 120 Hz movement, box sweeps,
  sliding and step climbing.
- [crates/bsp](crates/bsp) reads map data without graphics or browser dependencies.
- [crates/client](crates/client) provides the scene, simulation, renderer, WGSL
  shaders and WASM interface. Coordinates are in metres with +Y up and −Z forward.
- [web](web) handles browser input, the HUD and local file selection.

The bundled Tomorrow ExtraBold Italic font is distributed under the
[SIL Open Font License](web/fonts/OFL.txt).
