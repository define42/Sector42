# Sector42

A Rust and WebAssembly first-person engine for the browser. The client uses
`wgpu` with WebGPU and a WebGL 2 fallback. **Relay Station** is a short
single-player time trial built into the engine. Cross the bridge, pass through
the gate and find all three floating energy cores. The station, surface
textures and sky are generated locally. Select **Bot duel** for a one-on-one
match or **Drone hunt** to fight three waves of flying sentries. Use **Maps**
to play on local OpenArena, Quake or LibreQuake levels.

![Relay Station at dusk with an energy core above the bridge](docs/relay-station.jpg)

## Play OpenArena maps

Select **Play OpenArena** or open [the duel menu](http://localhost:3000/?openarena)
after starting the server. Choose Skelebot, Gargoyle, Merman or Space Marine
and a skill level. **Maps → Selected level → Open** switches arenas.

In an arena duel, use **1–9** for the gauntlet, machine gun, shotgun,
grenade launcher, rocket launcher, lightning gun, railgun, plasma gun and BFG.
Weapons have distinct ranges, damage and cooldowns. Watch out for splash
damage when firing near walls. Ammo is unlimited. Sector42 runs its own
first-to-five duel rules and bot AI. This mode omits pickups, jump pads,
moving doors, campaign progression and multiplayer.

During `make build`, [the arena packer](tools/arenas.py) reads the supplied
[PK3s](games/openarena) in filename order, applying later overrides. It
generates 85 individual map packs, shared materials, animated character
models, weapon assets and credits in `web/pkg/oa/`. The server distributes
only the generated subset. The browser requests the selected map and bot
on demand. **Maps → Credits and licenses** links to the included notices.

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
- `node --test tests/pk3.test.mjs` runs the optional PK3 reader tests with
  Node 24. It needs no game files or npm packages.

## Controls

| Action | Keyboard and mouse |
| --- | --- |
| Start or resume | Click the viewport or press Enter |
| Move | W A S D |
| Look | Mouse, drag or arrow keys |
| Sprint | Hold left Shift |
| Jump or swim up | Space |
| Fire pulse rifle | Hold left mouse button or F |
| Cycle loaded weapon models | Q during combat |
| Restart | R |
| Pause | Esc |
| Rise or descend in free flight | Space or left Ctrl |

On touchscreens use the left stick to move and drag the view to turn.

## Weapon packs

The built-in pulse rifle works without any additional files. To preview
your own PK3 models, select them in **Maps → Choose files**. You can choose
a weapon pack alone or alongside maps. Select **Weapon** before a
match or while paused. The selection applies to Bot duel and Drone hunt on
any map. It changes the first-person model and optional firing sound.
Outside the included arena duels, models use the pulse rifle rules.

To ship a pack with the site, put locally supplied PK3s in `assets/weapons/`
and run the following command at the repository root with Python 3 installed.

```sh
make weapons
```

The [bundler](tools/bundle_weapons.py) works offline. It processes archives
in filename order with later entries overriding earlier paths. It keeps
weapon models, textures, material files, icons, effects, short WAVs and
embedded license notices. It excludes maps, game code and music. Review
the output, credits and any source distribution obligations before publishing.
Commit `web/armory/index.json` and `web/armory/weapons.pk3` together for
deployment. The original inputs are Git-ignored and excluded from Docker.
This custom catalog starts empty and is separate from the arena pack.

For custom packs, use `models/weapons2/<id>/<id>.md3` or
`models/weapons/<id>/<id>.md3`. The loader displays the first frame and
can mount an optional `<id>_barrel.md3` on `tag_barrel`. Place referenced
images alongside the model and keep optional PCM firing sounds under
`sound/weapons/<id>/fire.wav` (maximum four seconds and 1 MiB). Custom packs do not define new gameplay rules.

## Play a single-player Bot duel

1. Select **Bot duel** on Relay Station to play immediately. To use an OpenArena
   map, open **Maps → Choose files** and select the PK3 files together from your
   local `baseoa` folder. Include the map and texture packs, such as
   `pak1-maps.pk3` and `pak4-textures.pk3`. A standalone IBSP46 file also
   works. Missing images get generated textures.
2. Select a skill from **1 · Rookie** to **5 · Expert** and press **Start duel**.
   The orange pointer tracks the bot. Aim for its visor, fire with the mouse
   or **F**, and use walls for cover. Moving sideways can throw off its aim.
3. First to five frags wins. Your score is on the left of the scoreline.
   Both players recover full health between points. Select **Rematch** to
   try another skill or **Next map** after a win. To pick an arena directly,
   press **Esc** and choose **Maps → Selected level → Open**.

The browser reads the selected files locally. Sector42 supplies the opponent,
weapons, scoring and movement. Its bot follows the terrain, searches for routes
around nearby obstacles and can relocate if it gets stuck. The engine does
not run OpenArena's game code, AAS navigation or tournament progression.
There are no item pickups, jump pads, scripted lifts or online matches.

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

- OpenArena PK3 and IBSP46 support includes indexed triangles, curved patches,
  baked RGB lighting and collision against static world brushes. Patches
  need underlying brushes for collision. Shader references resolve to a
  single local TGA, JPEG or PNG where possible. Animated effects, skyboxes
  and multipass materials are approximated or omitted.
- Select up to 64 PK3s containing up to 512 maps. The browser indexes their
  directories and reads the selected BSP and its textures on demand. Maps
  may use up to 256 materials. Extract release ZIPs before selecting PK3s.
- BSP29 and modern BSP2, with up to 256 texture layers sampled at 128 × 128.
  Include `palette.lmp` or a PAK containing `gfx/palette.lmp` for the intended
  colors. Otherwise the client uses Sector42's own color ramps.
- ZIP32 with stored or deflate compression. The library accepts up to 256
  matching files, 192 MiB per file and 320 MiB total after extraction.
- Tested against the 52 standalone BSPs in LibreQuake v0.09-beta's server
  package. No LibreQuake archives are included. To run the optional movement and
  automated combat test on a directory of playable BSPs, use

```sh
SECTOR42_MAPS=/absolute/path/to/maps cargo test -p sector42-client local_map_walkthrough -- --ignored --nocapture
```

The optional Bot duel test runs two matches per IBSP46 map, one with an
auto-aiming player and one with an idle player. Both outcomes were verified
on all 85 included OpenArena maps after applying patches.

```sh
SECTOR42_ARENAS=/absolute/path/to/maps cargo test -p sector42-client local_duel -- --ignored --nocapture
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
