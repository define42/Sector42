# Sector42

A Rust and WebAssembly first-person engine for the browser. The client uses
`wgpu` with WebGPU and a WebGL 2 fallback. **Relay Station** is a short
single-player time trial built into the engine. Cross the bridge, pass through
the gate and find all three floating energy cores. The station, surface
textures and sky are generated locally.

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
| Jump | Space |
| Restart | R |
| Pause | Esc |
| Rise or descend in a local map | Space or left Ctrl |

On touchscreens use the left stick to move and drag the view to turn.

## Local map viewer

Select **Load map** or drop a Quake BSP29 file or PACK archive onto the
viewport. Files stay in the browser. The importer looks for a player start
and prefers `maps/start.bsp` in an archive. Click **Demo** to return.

This first viewer supports free flight through static world geometry. It
triangulates faces, applies repeating texture coordinates and reads embedded
indexed textures. With no `gfx/palette.lmp` in the archive, indices display
as grayscale. The client accepts files up to 96 MiB and up to 256 texture
layers, sampled at 128 × 128. It uses simple directional shading. BSP
collision, lightmaps, animated entities and game scripts are outside this
version. Build GRP/MAP and DOOM WAD are not supported yet.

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
