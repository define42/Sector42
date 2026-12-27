// One short, non-musical sound effect per action. Audio starts on user input.
const $ = id => document.getElementById(id);
let audio, pendingSound, shotBuffer, soundVersion = 0;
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

export function refresh(engine,duel) {
  const events = engine.events();
  const kills = engine.kills();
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
    if (shotBuffer && audio.state === "running") {
      const source = audio.createBufferSource();
      const gain = audio.createGain();
      source.buffer = shotBuffer;
      gain.gain.value = 0.32;
      source.connect(gain).connect(audio.destination);
      source.start();
    } else pulse("sawtooth",670,42,0.17,0.055);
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
}
