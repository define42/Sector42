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
    for i in range(start,start+size,72):
        key = raw[i:i+64].split(b"\0")[0].decode("latin1").lower().replace("\\","/")
        paths.update(images(key))
    write_pack(name,paths)
    maps.append(name)
write_pack("materials", scripts)
for actor in actors:
    base = f"models/players/{actor}/"
    paths = {base+x for x in ("lower.md3","upper.md3","head.md3","animation.cfg")}
    for part in ("head","lower","upper"):
        skin = base+part+"_red.skin"
        paths.add(skin)
        for img in re.findall(r'[^,\s]+\.(?:jpg|tga|png)',data(skin).decode("latin1").lower()):
            paths.update(images(img))
    write_pack("bot-"+actor, paths)
bundle(root,out)
(out/"maps.json").write_text(json.dumps(maps))
(out/"credits.txt").write_text("\n\n".join(notices))
print(f"Built {len(maps)} maps, {len(actors)} opponents and weapon pack")
