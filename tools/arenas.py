"""Build on-demand map packs from local OpenArena data. Do not serve raw PK3s."""
from pathlib import Path
import json
import re
import struct
import zipfile
from bundle_weapons import bundle

root = Path("games/openarena")
out = Path("web/pkg/oa")
out.mkdir(parents=True, exist_ok=True)
actors = ("skelebot", "gargoyle", "merman", "smarine")
files = {}
notices = []
for path in sorted(root.glob("*.pk3")):
    if "mature" in path.name:
        continue
    pack = zipfile.ZipFile(path)
    for name in pack.namelist():
        key = name.lower().replace("\\", "/")
        if ".." in key.split("/") or key.startswith("/") or key.endswith("/"):
            continue
        files[key] = (pack, name)
        if key in ("credits", "copying", "license.txt", "sound/weapons/credits"):
            notices.append(path.name + " / " + name + "\n" + pack.read(name).decode("utf8","replace"))

def data(path):
    pack, name = files[path]
    return pack.read(name)

def write_pack(name, paths):
    with zipfile.ZipFile(out / (name+".pk3"),"w") as archive:
        for path in sorted(paths):
            archive.writestr(zipfile.ZipInfo(path), data(path), zipfile.ZIP_DEFLATED, 2)

shaders = {}
scripts = {p for p in files if re.fullmatch(r"scripts/[^/]+\.shader",p)}
for path in sorted(scripts):
    text = re.sub(r"//[^\n]*|/\*[\s\S]*?\*/","",data(path).decode("latin1").lower())
    for name, body in re.findall(r'([^{}\s"]+)\s*\{((?:[^{}]|\{[^{}]*\})*)\}',text):
        shaders[name] = re.findall(r'[\w./-]+\.(?:jpg|jpeg|tga|png)',body)

def images(name):
    for ref in [name, *shaders.get(name,[])]:
        path = re.sub(r'\.(?:jpg|jpeg|tga|png)$','',ref)
        for ext in (".tga",".jpg",".png",".jpeg"):
            if path+ext in files:
                yield path+ext

maps = []
for path in sorted(files):
    match = re.fullmatch(r"maps/([a-z0-9_-]+)\.bsp",path)
    if not match:
        continue
    name = match[1]
    raw = data(path)
    if raw[:8] != b"IBSP.\0\0\0":
        continue
    start, size = struct.unpack_from("<II",raw,16)
    paths = {path}
    navigation = f"maps/{name}.aas"
    if navigation in files:
        paths.add(navigation)
    for i in range(start,start+size,72):
        key = raw[i:i+64].split(b"\0")[0].decode("latin1").lower().replace("\\","/")
        paths.update(images(key))
    write_pack(name,paths)
    maps.append(name)
write_pack("materials", scripts)
# Only ship media needed for the duel. Reuse the material scripts for these
# models, including texture references outside the powerups directory.
items = {p for p in files if re.fullmatch(
    r"models/powerups/(ammo|armor|health|instant)/[^/]+\.(md3|jpg|tga|png)", p)}
for key in shaders:
    if key.startswith("models/powerups/") or key in (
            "redarmor", "yellowarmor", "quaddamage", "smallcross", "mediumcross",
            "largecross", "megacross", "rcad", "rcad.png"):
        items.update(images(key))
items.update(f"sound/{path}.wav" for path in (
    "misc/am_pkup", "misc/ar2_pkup", "misc/w_pkup", "world/jumppad",
    "items/m_health", "items/quaddamage", "items/regen", "items/haste"))
write_pack("items", items)

# Extract numeric settings from the supplied bot profiles as data only.
# scripts/bots.txt maps the Space Marine model to Grunt's character file.
profiles = {}
for actor in actors:
    character = "grunt" if actor == "smarine" else actor
    source = f"botfiles/bots/{character}_c.c"
    raw = data(source).decode("latin1")
    notices.append(source + "\n" + raw.split("#include")[0])
    settings = {}
    for skill, block in re.findall(r"skill\s+(\d+)\s*\{([^}]*)}", raw):
        settings[int(skill)] = [float(re.search(
            rf"CHARACTERISTIC_{key}\s+([0-9.]+)", block)[1])
            for key in ("ATTACK_SKILL", "AIM_ACCURACY", "REACTIONTIME", "AGGRESSION", "JUMPER")]
    profiles[actor] = settings
    base = f"models/players/{actor}/"
    paths = {base+x for x in ("lower.md3","upper.md3","head.md3","animation.cfg")}
    for part in ("head","lower","upper"):
        skin = base+part+"_red.skin"
        paths.add(skin)
        for img in re.findall(r'[^,\s]+\.(?:jpg|tga|png)',data(skin).decode("latin1").lower()):
            paths.update(images(img))
    write_pack("bot-"+actor, paths)
(out/"bots.json").write_text(json.dumps(profiles))
bundle(root,out)
(out/"maps.json").write_text(json.dumps(maps))
(out/"credits.txt").write_text("\n\n".join(notices))
print(f"Built {len(maps)} maps, {len(actors)} opponents and weapon pack")
