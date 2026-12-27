// One short, non-musical sound effect per action. Audio starts on user input.
const $ = id => document.getElementById(id);
let audio, pendingSound, shotBuffer, soundVersion = 0;
const itemSounds = new Map();

// Arena assets can arrive before the first user gesture enables Web Audio.
export function setItemSound(path, bytes) {
  if (!bytes?.length) return itemSounds.delete(path);
  itemSounds.set(path, bytes);
  if (!audio) return;
  audio.decodeAudioData(bytes.slice().buffer).then(buffer => {
    if (itemSounds.get(path) === bytes) itemSounds.set(path, buffer);
  }).catch(() => {
    if (itemSounds.get(path) === bytes) itemSounds.delete(path);
  });
}

function playCue(buffer, volume) {
  if (!buffer || buffer instanceof Uint8Array || audio?.state !== "running") return false;
  const source = audio.createBufferSource();
  const gain = audio.createGain();
  source.buffer = buffer;
  gain.gain.value = volume;
  source.connect(gain).connect(audio.destination);
  source.start();
  return true;
}

export function setShotSound(bytes) {
  const version = ++soundVersion;
  shotBuffer = null;
  pendingSound = bytes?.length ? bytes : null;
  if (!audio || !pendingSound) return;
  pendingSound = null;
  audio.decodeAudioData(bytes.slice().buffer).then(buffer => {
    if (version === soundVersion) shotBuffer = buffer;
  }).catch(() => {}); // Keep the synthesized shot if decoding fails.
}

export function enableEffects() {
  if (!window.AudioContext) return;
  audio ??= new AudioContext();
  if (audio.state === "suspended") audio.resume();
  if (pendingSound) setShotSound(pendingSound);
  for (const [path, data] of itemSounds) {
    if (data instanceof Uint8Array) setItemSound(path, data);
  }
}

function pulse(type, from, to, duration, volume) {
  if (!audio || audio.state !== "running") return;
  const start = audio.currentTime;
  const oscillator = audio.createOscillator();
  const gain = audio.createGain();
  oscillator.type = type;
  oscillator.frequency.setValueAtTime(from, start);
  oscillator.frequency.exponentialRampToValueAtTime(to, start + duration);
  gain.gain.setValueAtTime(volume, start);
  gain.gain.exponentialRampToValueAtTime(0.0001, start + duration);
  oscillator.connect(gain).connect(audio.destination);
  oscillator.start(start);
  oscillator.stop(start + duration);
}

// Item model names are stable across arenas. Pickup amounts may be overridden
// by the map, so show the actual new totals in the HUD.
const itemNames = {
  "health/small_cross": "Small health", "health/medium_cross": "Health",
  "health/large_cross": "Large health", "health/mega_cross": "Mega health",
  "armor/shard": "Armor shard", "armor/armor_yel": "Combat armor", "armor/armor_red": "Heavy armor",
  "instant/quad": "Quad damage", "instant/regen": "Regeneration", "instant/haste": "Haste",
  machinegun: "Machine gun", shotgun: "Shotgun", grenadel: "Grenade launcher",
  rocketl: "Rocket launcher", lightning: "Lightning gun", railgun: "Railgun",
  plasma: "Plasma gun", bfg: "BFG",
  "ammo/machinegunam": "Bullets", "ammo/shotgunam": "Shells", "ammo/grenadeam": "Grenades",
  "ammo/rocketam": "Rockets", "ammo/lightningam": "Lightning ammo", "ammo/railgunam": "Slugs",
  "ammo/plasmaam": "Plasma cells", "ammo/bfgam": "BFG ammo"
};
const itemCues = {
  ammo: "misc/am_pkup", armor: "misc/ar2_pkup", health: "items/m_health",
  "instant/quad": "items/quaddamage", "instant/regen": "items/regen", "instant/haste": "items/haste"
};

function effect(id, label, seconds) {
  $(id).hidden = seconds <= 0;
  const text = label + " " + Math.ceil(seconds) + "s";
  if (seconds > 0 && $(id).textContent !== text) $(id).textContent = text;
}

function arenaStatus(engine, active) {
  $("protection").hidden = $("rounds").hidden = $("botArmor").hidden = !active;
  $("powers").hidden = !active;
  if (!active) return;
  $("armor").textContent = engine.armor();
  $("botArmor").textContent = engine.rival_armor() + " ARMOR";
  const ammo = engine.ammo();
  $("ammo").textContent = ammo < 0 ? "∞" : ammo;
  $("ammo").classList.toggle("empty", ammo === 0);
  effect("haste", "Haste", engine.haste());
  effect("quad", "Quad", engine.quad());
  effect("regen", "Regen", engine.regen());
  const model = engine.pickup();
  if (!model) return;
  const cue = itemCues[model] || itemCues[model.split("/")[0]] || "misc/w_pkup";
  playCue(itemSounds.get(cue), 0.42);
  return itemNames[model];
}

export function refresh(engine, duel, arena) {
  const events = engine.events();
  const kills = engine.kills();
  const pickup = arenaStatus(engine, arena && duel);
  if (engine.pad_launch()) playCue(itemSounds.get("world/jumppad"), 0.4);
  $("kills").textContent = duel ? kills + " – " + engine.rival_points() : kills + " / 9";
  $("wave").textContent = duel ? "BOT " + engine.rival_health() + " HP" :
    "WAVE " + Math.min(3, 1 + Math.floor(kills / 3)) + " / 3";
  $("hp").textContent = engine.health();
  const angle = engine.bearing();
  $("radar").hidden = !Number.isFinite(angle);
  $("radar").style.transform = "rotate(" + angle + "rad)";
  if (events & 1) {
    if (!$("weapon").hidden) {
      $("weapon").animate([{transform:"translate(1.7%,4%)"}, {transform:"none"}], 165);
      document.querySelector("#weapon i").animate([{opacity:1},{opacity:0}], 110);
    }
    if (!playCue(shotBuffer, 0.32)) pulse("sawtooth",670,42,0.17,0.055);
  }
  if (events & 2) {
    $("crosshair").animate([{scale:1.75,backgroundColor:"#ff713b"}, {scale:1}],160);
    pulse("sine",1630,620,0.08,0.07);
  }
  if (events & 4) pulse("triangle",180,20,0.35,0.3);
  if (events & 8) {
    $("damage").animate([{opacity:0.87},{opacity:0}],420);
    pulse("square",104,40,0.25,0.07);
  }
  if (duel) {
    if (events & 64) pulse("triangle",380,68,0.21,0.16);
    if (events & 4) return "You scored";
    if (events & 32) return "Bot scored · Respawning";
  }
  return pickup;
}
