#!/usr/bin/env python3
"""Construye el catálogo de carátulas de Puente (servidor/caratulas/img + indice.json).

- Juegos de PC en Steam: se guarda su número de Steam (Puente baja la portada oficial 600x900).
- El resto (otros launchers, consolas): la portada de su ficha de Wikipedia, ajustada a 600x900
  (si no es vertical, sobre un fondo hecho con la propia imagen desenfocada).

Uso: python3 construir.py [--solo-faltan]
"""
import io, json, os, re, sys, time, unicodedata, urllib.parse, urllib.request
from PIL import Image, ImageFilter, ImageEnhance

sys.path.insert(0, os.path.dirname(__file__))
from juegos import PC, ALIAS, CONSOLE

HERE = os.path.dirname(os.path.abspath(__file__))
IMG = os.path.join(HERE, "img")
INDEX = os.path.join(HERE, "img", "indice.json")
UA = "PuenteRemotePlay/1.0 (game cover catalog)"
os.makedirs(IMG, exist_ok=True)


def norm(s):
    s = unicodedata.normalize("NFKD", s)
    return "".join(c for c in s.lower() if c.isalnum())


def words(s):
    stop = {"the", "a", "of", "and", "el", "la", "de"}
    return [w for w in re.split(r"[^0-9a-z]+", unicodedata.normalize("NFKD", s).lower()) if w and w not in stop]


def similar(a, b):
    if norm(a) == norm(b):
        return True
    wa, wb = words(a), words(b)
    if not wa or not wb or wa[0] != wb[0]:
        return False
    common = sum(1 for w in wa if w in wb)
    short, long_ = sorted([len(wa), len(wb)])
    extra = [w for w in (wa + wb) if not (w in wa and w in wb)]
    # «Path of Exile» ≠ «Path of Exile 2»: un número o «ii» de más es otro juego
    if any((w.isdigit() and len(w) <= 2) or w in ("ii", "iii", "iv", "remake", "remastered", "hd") for w in extra):
        return False
    return common == short and long_ - short <= 2


def get(url, params=None, binary=False, tries=3):
    if params:
        url += "?" + urllib.parse.urlencode(params)
    for i in range(tries):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": UA})
            with urllib.request.urlopen(req, timeout=20) as r:
                data = r.read()
            return data if binary else json.loads(data.decode("utf-8"))
        except Exception as e:  # noqa
            if "429" in str(e) or "Too Many" in str(e):
                time.sleep(10 * (i + 1))
            elif i == tries - 1:
                return None
            else:
                time.sleep(1)
    return None


def steam_id(name):
    r = get("https://store.steampowered.com/api/storesearch/", {"term": name, "l": "english", "cc": "US"})
    items = (r or {}).get("items", [])
    items = sorted(items, key=lambda it: norm(it["name"]) != norm(name))  # primero el nombre exacto
    for it in items:
        if similar(it["name"], name):
            # que tenga portada vertical
            img = get(f"https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{it['id']}/library_600x900.jpg", binary=True)
            if img and len(img) > 5000:
                return it["id"], it["name"]
    return None


WIKI = "https://en.wikipedia.org/w/api.php"


def infobox_image(wikitext):
    for line in wikitext.splitlines():
        l = line.strip().lstrip("|").strip()
        for k in ("image", "cover", "logo"):
            if l.startswith(k):
                rest = l[len(k):].strip()
                if rest.startswith("="):
                    v = rest[1:].strip()
                    v = re.sub(r"^\[\[(File|Image):", "", v)
                    v = re.split(r"[|\]<{]", v)[0].strip()
                    if "." in v:
                        return v
    return None


def wiki_cover(name, hint="", title=None):
    time.sleep(0.6)
    if not title:
        r = get(WIKI, {"action": "query", "format": "json", "list": "search", "srsearch": f"{name} {hint} video game", "srlimit": 6})
        hits = [h["title"] for h in (r or {}).get("query", {}).get("search", [])]
        title = next((t for t in hits if similar(t.split(" (")[0], name)), None)
        if not title:
            return None
    p = get(WIKI, {"action": "parse", "format": "json", "page": title, "prop": "wikitext", "section": 0, "redirects": 1})
    wt = (((p or {}).get("parse") or {}).get("wikitext") or {}).get("*")
    if not wt:
        return None
    f = infobox_image(wt)
    if not f:
        return None
    info = get(WIKI, {"action": "query", "format": "json", "titles": f"File:{f}", "prop": "imageinfo", "iiprop": "url", "iiurlwidth": 700})
    pages = ((info or {}).get("query") or {}).get("pages") or {}
    for pg in pages.values():
        ii = (pg.get("imageinfo") or [{}])[0]
        url = ii.get("thumburl") or ii.get("url")
        if url:
            return get(url, binary=True)
    return None


def to_cover(data):
    """600x900 llenando todo el marco (recorte centrado). Las imágenes apaisadas (logos) no valen."""
    im = Image.open(io.BytesIO(data)).convert("RGB")
    w, h = im.size
    W, H = 600, 900
    ar = w / h
    if ar > 0.9 or ar < 0.45 or h < 250:
        raise ValueError(f"no es una portada vertical ({w}x{h})")
    target = W / H
    if ar > target:
        nw = int(h * target)
        im = im.crop(((w - nw) // 2, 0, (w - nw) // 2 + nw, h))
    else:
        nh = int(w / target)
        im = im.crop((0, (h - nh) // 2, w, (h - nh) // 2 + nh))
    return im.resize((W, H), Image.LANCZOS)


def save(slug, data):
    try:
        im = to_cover(data)
    except Exception as e:  # noqa
        print("   imagen no válida:", e)
        return None
    fn = f"{slug}.jpg"
    im.save(os.path.join(IMG, fn), quality=86)
    return fn


def main():
    only_missing = "--solo-faltan" in sys.argv
    index = json.load(open(INDEX)) if os.path.exists(INDEX) else {}
    missing = []
    for name in PC:
        key = norm(name)
        if only_missing and key in index:
            continue
        sid = steam_id(name)
        if sid:
            index[key] = {"steam": sid[0]}
            print(f"steam  {name} → {sid[0]} ({sid[1]})")
        else:
            data = wiki_cover(name)
            fn = save(key, data) if data else None
            if fn:
                index[key] = {"file": fn}
                print(f"wiki   {name} → {fn}")
            else:
                missing.append(name)
                print(f"FALTA  {name}")
        for a in ALIAS.get(name, []):
            if key in index:
                index[norm(a)] = index[key]
    hints = {"switch": "Nintendo Switch", "ps2": "PlayStation 2", "gamecube": "GameCube", "wii": "Wii", "3ds": "Nintendo 3DS"}
    for name, plat, title in CONSOLE:
        key = f"{plat}:{norm(name)}"
        if only_missing and key in index:
            continue
        data = wiki_cover(name, hints.get(plat, ""), title)
        fn = save(f"{plat}-{norm(name)}", data) if data else None
        if fn:
            index[key] = {"file": fn}
            print(f"wiki   [{plat}] {name} → {fn}")
        else:
            missing.append(f"[{plat}] {name}")
            print(f"FALTA  [{plat}] {name}")
    json.dump(index, open(INDEX, "w"), ensure_ascii=False, indent=0, sort_keys=True)
    print(f"\n{len(index)} entradas · faltan {len(missing)}: {missing}")


if __name__ == "__main__":
    main()
