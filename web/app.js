import { arenaCollection, loadActor } from "./arena.js";
import { inspect, openLevel } from "./maps.js";
import { enableEffects, refresh, setShotSound } from "./hunt.js";
import { Armory, bundledWeapons } from "./armory.js";
import init, { Engine } from "./pkg/sector42_client.js";

const $ = id => document.getElementById(id);
let canvas = document.querySelector("canvas");
const title = document.querySelector("h1");
const gameKeys = ["KeyW","KeyS","KeyA","KeyD","ShiftLeft","Space","ControlLeft","KeyF"];
const held = new Set();
const touch = matchMedia("(pointer:coarse)").matches;
let engine, armory, playing = false, imported = false, busy = true;
let elapsed = 0, score = 0, last = 0, frames = 0, sample = 0, messageTimeout;
let drag = null, stick = 0, stickId = null, jumping = false;
let quality = 1;
let map = "Relay Station";
let levelIndex = 0;
let collection, mode = "course", firing = false, tap = false;
const inArena = () => imported && !!collection?.arena;
const library = $("library");
function ended() {
  if (mode === "duel") return engine.kills() >= 5 || engine.rival_points() >= 5;
  if (mode === "hunt") return engine.kills() === 9 || !engine.health();
  return score === 3;
}

function notify(text, duration = 3600) {
  $("notice").textContent = text;
  $("notice").hidden = false;
  clearTimeout(messageTimeout);
  if (duration) messageTimeout = setTimeout(() => $("notice").hidden = true, duration);
}

function showMenu() {
  const finished = ended();
  const hunting = mode !== "course", duel = mode === "duel";
  const flying = imported && !hunting;
  const dead = duel ? engine.rival_points() >= 5 : hunting && !engine.health();
  $("intro").hidden = playing;
  $("crosshair").hidden = !playing;
  $("touch").hidden = !playing || !touch;
  $("hud").hidden = hunting || imported || (!playing && !elapsed);
  $("battle").hidden = !playing || !hunting;
  $("fire").hidden = $("fireHint").hidden = !hunting;
  document.body.classList.toggle("battling", playing && hunting);
  $("arenaStart").hidden = imported || playing || elapsed > 0 || hunting;
  $("opponent").hidden = !inArena() || !duel;
  $("actor").disabled = busy;
  $("home").hidden = !imported;
  $("next").hidden = !imported || !finished || dead || collection.levels.length < 2;
  $("next").disabled = busy;
  for (const id of ["load","play","home","course","browse","switch","arenaStart","arenaOpen"]) $(id).disabled = busy;
  for (const id of ["hunt","duel"]) {
    $(id).disabled = busy || !engine.can_hunt();
    $(id).title = engine.can_hunt() ? "" : "This map has no collision hulls";
    $(id).setAttribute("aria-pressed", mode === id);
  }
  $("skill").hidden = !duel || (elapsed > 0 && !finished);
  $("inventory").hidden = !inArena() || !duel;
  $("model").hidden = !hunting || !armory.items.length;
  $("weaponSelect").disabled = busy;
  $("difficulty").disabled = busy;
  $("course").setAttribute("aria-pressed", mode === "course");
  $("course").textContent = imported ? "Free flight" : "Time trial";
  $("label").textContent = duel && finished ? (dead ? "Defeat" : "Victory") :
    dead ? "Signal lost" : finished ? "Run complete" : elapsed ? "Paused" :
    duel && inArena() ? "OpenArena · Bot duel" : duel ? "Bot duel" : hunting ? "Drone hunt" : flying ? "Map viewer" : "Demo map";
  title.textContent = map;
  const fireHint = touch ? "Hold Fire to shoot." : "Hold left click or F to fire.";
  $("objective").textContent = duel && (finished || elapsed) ?
    "You " + engine.kills() + " – " + engine.rival_points() + " Bot · " + clock(elapsed) :
    duel && inArena() ? "First to 5 frags. " + (touch ? "Hold Fire to shoot." : "F or click to fire · 1–9 or Q to switch.") :
    duel ? "First to 5 frags. " + fireHint :
    dead ? engine.kills()+" / 9 drones down. Try again." :
    finished ? (hunting ? "All drones down in " : "All cores recovered in ") + clock(elapsed) + "." :
    hunting ? "Survive three waves. " + fireHint :
    flying ? "Free flight · " + (touch ? "Drag to look and fly forward to ascend." : "Space to rise, Ctrl to descend.") :
    "Collect all 3 energy cores as fast as you can.";
  $("action").textContent = finished ? (duel ? "Rematch" : "Run again") : elapsed ? "Resume" :
    duel ? "Start duel" : hunting ? "Start hunt" : flying ? "Explore map" : "Start run";
  $("jumptext").textContent = $("jump").textContent = flying ? "Rise" : "Jump";
  document.title = "Sector42 · " + map;
}

function reset() {
  engine.restart(mode === "hunt", mode === "duel", Number($("difficulty").value));
  if (inArena()) engine.select_weapon(armory.current);
  firing = tap = false;
  score = elapsed = 0;
  $("score").textContent = 0;
  $("timer").textContent = clock(0);
  $("notice").hidden = true;
  showMenu();
}

function pause() {
  if (!playing) return;
  playing = false;
  drag = stickId = null;
  stick = 0;
  jumping = firing = tap = false;
  $("stick").firstElementChild.style.transform = "";
  held.clear();
  if (document.pointerLockElement) document.exitPointerLock();
  showMenu();
}

function play() {
  if (playing || busy || library.open) return;
  if (ended()) reset();
  if (mode !== "course") {
    try { enableEffects(); } catch { notify("Audio unavailable"); }
  }
  playing = true;
  $("notice").hidden = true;
  showMenu();
  document.activeElement?.blur();
  if (!touch && canvas.requestPointerLock) {
    canvas.requestPointerLock()?.catch(() => notify("Drag to look around or use the arrow keys."));
  }
}

function clock(seconds) {
  const pad = x => Math.floor(x).toString().padStart(2, "0");
  return pad(seconds/60) + ":" + pad(seconds%60) + "." + pad((seconds*100)%100);
}

function frame(now) {
  const dt = Math.min(0.25, (now-last)/1000);
  last = now;
  const scale = (playing ? quality : 1) * Math.min(devicePixelRatio, 1.5, 1920 / Math.max(1, canvas.clientWidth, canvas.clientHeight));
  const w = Math.round(canvas.clientWidth*scale), h = Math.round(canvas.clientHeight*scale);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  let keys = stick | (jumping ? 32 : 0) | (firing || tap ? 128 : 0);
  tap = false;
  if (playing) {
    elapsed += dt;
    gameKeys.forEach((code,i) => {if (held.has(code)) keys |= 1<<i;});
    const turn = (a,b) => (Number(held.has(a))-Number(held.has(b)))*dt*750;
    engine.look(turn("ArrowRight","ArrowLeft"),turn("ArrowDown","ArrowUp"));
    $("timer").textContent = clock(elapsed);
  }
  try {
    const mask = engine.frame(w,h,playing ? dt : 0,now/1000,keys);
    const count = (mask&1) + ((mask>>1)&1) + ((mask>>2)&1);
    if (playing && mode !== "course") {
      const point = refresh(engine,mode === "duel");
      if (point) notify(point,1050);
      if (ended()) { $("notice").hidden = true; pause(); }
    } else if (count !== score) {
      score = count;
      $("score").textContent = score;
      if (score === 3) { $("notice").hidden = true; pause(); }
      else notify(score === 1 ? "Core secured · Two more beyond the gate" : "Core secured · One remaining",1800);
    }
  } catch (error) {
    pause();
    notify("Rendering stopped. Reload to retry. " + error,0);
    return;
  }
  frames++;
  if (now-sample >= 750) {
    const fps = frames*1000/(now-sample);
    $("fps").textContent = Math.round(fps) + " FPS";
    // Preserve native UI resolution and scale only the 3D framebuffer.
    if (fps < 30) quality = Math.max(0.45, quality * 0.75);
    if (fps > 55) quality = Math.min(1, quality + 0.05);
    frames = 0;
    sample = now;
  }
  requestAnimationFrame(frame);
}

async function loadModels(pack, bundled = false) {
  const task = armory.load(pack,bundled);
  $("weaponSelect").replaceChildren(new Option("Pulse rifle",""),
    ...armory.items.map(m => new Option(m.label,m.id)));
  $("inventory").replaceChildren(...pack.weapons.filter(m => m.icon).map((w,i) => {
    const slot = document.createElement("span");
    slot.dataset.id=w.id;
    slot.append(w.icon, String(i+1));
    return slot;
  }));
  await task;
}

$("weaponSelect").onchange = e => {
  armory.equip(e.target.value).catch(err => notify("Could not load weapon. " + err));
};

async function load(files, index = 0) {
  if (busy) return;
  pause();
  busy = true;
  showMenu();
  if (!library.open) library.showModal();
  $("fileStatus").textContent = "Reading map data…";
  try {
    const next = files === "arena" ? await arenaCollection() : files ? await inspect(files) : collection;
    if (files === "arena") index = next.levels.findIndex(level => level.label === "oa_rpg3dm2");
    const switching = !inArena() || !next.arena;
    if (next.levels.length) {
      map = await openLevel(engine,next,index);
      if (inArena() && !next.arena) leaveArena();
      collection = next;
      levelIndex = index;
      imported = true;
      mode = !engine.can_hunt() ? "course" : next.levels[index].bytes ? "duel" : "hunt";
      reset();
    } else if (mode === "course" && engine.can_hunt()) {
      mode = "duel";
      reset();
    }
    if (inArena() && switching && next.arena) {
      try {
        await loadModels(next.arena);
        await loadActor(engine,next.arena,$("actor").value);
      } catch (error) { notify("Using fallback equipment. " + error); }
    }
    if (files && next.weapons.length) {
      try { await loadModels(next); }
      catch (error) { notify("Could not load weapon. " + error); }
    }
    $("fileStatus").textContent = "";
    library.close();
    if (mode === "course") notify("No player collision data. Free flight is available.");
  } catch (error) {
    $("fileStatus").textContent = "Could not open map. " + error;
  } finally {
    busy = false;
    showMenu();
  }
}

function leaveArena() {
  engine.clear_actor();
  armory.equip("");
  armory.items = armory.bundled;
  $("weaponSelect").replaceChildren(new Option("Pulse rifle",""),
    ...armory.items.map(m => new Option(m.label,m.id)));
}

$("actor").onchange = async () => {
  if (busy || !inArena()) return;
  $("notice").hidden=true;
  busy = true;
  showMenu();
  try { await loadActor(engine,collection.arena,$("actor").value); }
  catch (error) { notify("Could not load opponent. " + error); }
  finally { busy = false; showMenu(); }
};
$("arenaOpen").onclick = $("arenaStart").onclick = () => load("arena");
$("load").onclick = () => { pause(); library.showModal(); };
$("browse").onclick = () => $("file").click();
$("close").onclick = () => library.close();
$("next").onclick = () => load(null, (levelIndex + 1) % collection.levels.length);
$("switch").onclick = () => load(null, Number($("level").value));
$("file").onchange = e => {
  const files = Array.from(e.target.files);
  e.target.value = "";
  if (files.length) load(files);
};
$("home").onclick = () => {
  if (busy) return;
  pause();
  if (inArena()) leaveArena();
  engine.station();
  map = "Relay Station";
  imported = false;
  mode = "course";
  reset();
};
for (const id of ["course","hunt","duel"]) {
  $(id).onclick = () => {
    if (busy || mode === id) return;
    pause();
    mode = id;
    reset();
  };
}
$("difficulty").onchange = () => { if (!ended()) reset(); };
window.ondragover = e => { e.preventDefault(); $("drop").hidden = false; };
window.ondragleave = e => { if (!e.relatedTarget) $("drop").hidden = true; };
window.ondrop = e => { e.preventDefault(); $("drop").hidden = true; load(Array.from(e.dataTransfer.files)); };
$("expand").hidden = !document.fullscreenEnabled;
$("expand").onclick = async () => {
  try {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await document.documentElement.requestFullscreen();
  } catch { notify("Fullscreen is unavailable in this browser."); }
};
$("play").onclick = play;
$("pause").onclick = pause;
window.onblur = pause;
document.onpointerlockchange = () => { if (!document.pointerLockElement) pause(); };
window.onkeydown = e => {
  if (busy || library.open || e.altKey || e.metaKey || (!playing && e.ctrlKey)) return;
  if (e.code === "Escape") return pause();
  if (!playing && e.target.tagName === "SELECT") return;
  if (e.code === "Enter" && !playing && e.target.tagName !== "BUTTON") return play();
  if (e.ctrlKey && e.code === "KeyR") return;
  if (e.code === "KeyR" && !e.repeat) return reset();
  if (!playing) return;
  if (mode === "duel" && inArena() && /^Digit[1-9]$/.test(e.code) && !e.repeat) {
    const item = collection.arena.weapons[Number(e.code[5])-1];
    if (item) armory.equip(item.id).catch(error=>notify(String(error)));
  }
  if (mode !== "course" && armory.items.length && e.code === "KeyQ" && !e.repeat) {
    const select = $("weaponSelect");
    select.selectedIndex = (select.selectedIndex + 1) % select.length;
    select.dispatchEvent(new Event("change"));
  }
  if (e.code === "KeyF" && !e.repeat) tap = true;
  if (gameKeys.includes(e.code) || e.code.startsWith("Arrow")) {
    e.preventDefault();
    held.add(e.code);
  }
};
window.onkeyup = e => held.delete(e.code);

function controls() {
  canvas.onclick = () => { if (!ended()) play(); };
  const shoot = () => { if (playing && mode !== "course") firing = tap = true; };
  canvas.onmousedown = e => { if (!touch && e.button === 0) shoot(); };
  window.onmouseup = () => firing = false;
  $("fire").onpointerdown = e => { $("fire").setPointerCapture(e.pointerId); shoot(); };
  $("fire").onlostpointercapture = () => firing = false;
  document.onmousemove = e => {
    if (playing && document.pointerLockElement === canvas) engine.look(e.movementX, e.movementY);
  };
  canvas.onpointerdown = e => {
    if (!playing || document.pointerLockElement) return;
    canvas.setPointerCapture(e.pointerId);
    drag = e;
  };
  canvas.onpointermove = e => {
    if (drag?.pointerId !== e.pointerId || !playing || document.pointerLockElement) return;
    engine.look((e.clientX-drag.clientX)*2, (e.clientY-drag.clientY)*2);
    drag = e;
  };
  canvas.onlostpointercapture = () => drag = null;
  const pad = $("stick");
  pad.onpointerdown = e => {
    pad.setPointerCapture(e.pointerId);
    stickId = e.pointerId;
    pad.onpointermove(e);
  };
  pad.onpointermove = e => {
    if (stickId !== e.pointerId) return;
    const rect = pad.getBoundingClientRect();
    const x = e.clientX-rect.x-56, y = e.clientY-rect.y-56;
    const scale = Math.min(1,36/Math.hypot(x,y));
    pad.firstElementChild.style.transform = "translate("+x*scale+"px,"+y*scale+"px)";
    stick = (y < -12 ? 1 : y > 12 ? 2 : 0) | (x < -12 ? 4 : x > 12 ? 8 : 0);
    if (Math.hypot(x,y)>55) stick |= 16;
  };
  pad.onlostpointercapture = () => {
    stickId = null;
    stick = 0;
    pad.firstElementChild.style.transform = "";
  };
  $("jump").onpointerdown = e => { $("jump").setPointerCapture(e.pointerId); jumping = true; };
  $("jump").onlostpointercapture = () => jumping = false;
}

try {
  await init();
  try {
    engine = await Engine.start(canvas,new URLSearchParams(location.search).has("webgl"));
  } catch (err) {
    console.warn("Retrying with a fresh WebGL canvas",err);
    const fresh = canvas.cloneNode();
    canvas.replaceWith(fresh);
    canvas = fresh;
    engine = await Engine.start(canvas,true);
  }
  $("backend").textContent = engine.backend();
  armory = new Armory(engine,(model, sound) => {
    $("weapon").hidden = !!model;
    $("weaponSelect").value = model?.id ?? "";
    engine.select_weapon(inArena() ? model?.id ?? "" : "");
    for (const slot of $("inventory").children) slot.classList.toggle("selected",slot.dataset.id===model?.id);
    setShotSound(sound);
    if (playing) notify(model?.label ?? "Pulse rifle",900);
  });
  try {
    const pack = await bundledWeapons();
    if (pack) await loadModels(pack,true);
  } catch (error) {
    notify("Using the pulse rifle. " + error);
  }
  document.body.classList.add("ready");
  busy = false;
  controls();
  if (new URLSearchParams(location.search).has("openarena")) await load("arena");
  showMenu();
  sample = last = performance.now();
  requestAnimationFrame(frame);
} catch (error) {
  console.error(error);
  $("backend").textContent = "Offline";
  $("action").textContent = "Unavailable";
  notify("Could not start the renderer. Enable WebGPU or WebGL 2 and reload.",0);
}
