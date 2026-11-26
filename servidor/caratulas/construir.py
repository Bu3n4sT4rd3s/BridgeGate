#!/usr/bin/env python3
"""Construye el catálogo de carátulas de Puente (servidor/caratulas/img + indice.json).

- Juegos de PC en Steam: se guarda su número de Steam (Puente baja la portada oficial 600x900).
- El resto (otros launchers, consolas): la portada de su ficha de Wikipedia, ajustada a 600x900
  (si no es vertical, sobre un fondo hecho con la propia imagen desenfocada).

Uso: python3 construir.py [--solo-faltan]
"""
import hashlib, io, json, os, re, sys, time, unicodedata, urllib.parse, urllib.request
from PIL import Image, ImageFilter, ImageEnhance

sys.path.insert(0, os.path.dirname(__file__))
from juegos import PC, ALIAS, CONSOLE, STEAM, MS, WIKI_TITLE, MS_FIRST

HERE = os.path.dirname(os.path.abspath(__file__))
IMG = os.path.join(HERE, "img")
INDEX = os.path.join(HERE, "img", "indice.json")
UA = "PuenteRemotePlay/1.0 (game cover catalog)"
os.makedirs(IMG, exist_ok=True)


def norm(s):
    s = unicodedata.normalize("NFKD", re.sub("[™®©]", "", s))
    return "".join(c for c in s.lower() if c.isalnum())


def words(s):
    stop = {"the", "a", "of", "and", "el", "la", "de", "s"}
    s = re.sub("[™®©]", "", s).replace("'", "")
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
    # solo se toleran palabras de edición («Enhanced», «Director's Cut», «2025 Edition»…)
    ok = {"edition", "enhanced", "complete", "ultimate", "definitive", "director", "directors", "cut", "goty", "game",
          "year", "deluxe", "standard", "legacy", "online", "free", "trial", "tm", "season", "classic", "collection"}
    if any(not (w in ok or (w.isdigit() and len(w) == 4)) for w in extra):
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


def steam_capsule(appid):
    """Portada vertical oficial de Steam (la ruta real sale de su API, que a veces lleva un hash)."""
    q = {"ids": [{"appid": appid}], "context": {"language": "english", "country_code": "US"}, "data_request": {"include_assets": True}}
    r = get("https://api.steampowered.com/IStoreBrowseService/GetItems/v1/", {"input_json": json.dumps(q)})
    try:
        it = r["response"]["store_items"][0]
        assets = it["assets"]
        fmt = assets["asset_url_format"]
    except Exception:  # noqa
        return None, None
    for k in ("library_capsule_2x", "library_capsule"):
        if assets.get(k):
            d = get("https://shared.cloudflare.steamstatic.com/store_item_assets/" + fmt.replace("${FILENAME}", assets[k]), binary=True)
            if d and len(d) > 5000:
                return d, it.get("name")
    return None, it.get("name")


def steam_search(name):
    r = get("https://store.steampowered.com/api/storesearch/", {"term": name, "l": "english", "cc": "US"})
    items = (r or {}).get("items", [])
    items = sorted(items, key=lambda it: norm(it["name"]) != norm(name))  # primero el nombre exacto
    for it in items:
        if similar(it["name"], name):
            d, n = steam_capsule(it["id"])
            if d:
                return d, it["id"], n
    return None


def epic_cover(name):
    """Portada vertical (1200x1600) de la tienda de Epic, por el «slug» del juego."""
    base = re.sub(r"[™®©':!.,]", "", name.lower())
    slugs = [re.sub(r"[^a-z0-9]+", "-", base).strip("-")]
    for slug in slugs:
        t = get(f"https://store-content-ipv4.ak.epicgames.com/api/en-US/content/products/{slug}", binary=True)
        if not t:
            continue
        t = t.decode("utf-8", "replace")
        urls = re.findall(r'https://cdn[0-9]*\.unrealengine\.com/[^"]+?\.(?:jpg|png|jpeg)', t)
        tall = [u for u in urls if re.search(r"(?i)1200x1600|tall|portrait|vertical", u)]
        for u in tall[:3]:
            d = get(u, binary=True)
            if d:
                return d
    return None


def ms_store_cover(name, by_id=False):
    """Póster vertical (720x1080) de la Microsoft Store (por nombre, o por su id si `by_id`)."""
    r = {"Results": [{"Products": [{"Title": "", "ProductId": name}]}]} if by_id else get("https://displaycatalog.mp.microsoft.com/v7.0/productFamilies/autosuggest",
            {"query": name, "market": "US", "languages": "en-US", "productFamilyNames": "apps,games"})
    ids = []
    for fam in (r or {}).get("Results", []):
        for p in fam.get("Products", []):
            t = re.sub(r"(?i)\s*(- xbox|for windows( 10)?|- windows|\(windows\)|pc)\s*$", "", p.get("Title", ""))
            if (by_id or similar(t, name)) and p.get("ProductId"):
                ids.append(p["ProductId"])
    for pid in ids[:3]:
        d = get("https://displaycatalog.mp.microsoft.com/v7.0/products", {"bigIds": pid, "market": "US", "languages": "en-US"})
        try:
            imgs = d["Products"][0]["LocalizedProperties"][0]["Images"]
        except Exception:  # noqa
            continue
        posters = sorted((i for i in imgs if i.get("ImagePurpose") == "Poster"), key=lambda i: -i.get("Height", 0))
        for i in posters[:1]:
            u = i["Uri"]
            img = get(("https:" + u) if u.startswith("//") else u, binary=True)
            if img:
                return img
    return None


TDB = {"switch": ("switchtdb", "switch"), "wii": ("wiitdb", "wii"), "gamecube": ("wiitdb", "wii"), "3ds": ("3dstdb", "3ds"), "wiiu": ("wiiutdb", "wiiu")}
_tdb_cache = {}


def gametdb_cover(name, plat):
    """Portada de caja de GameTDB (consolas de Nintendo), buscando el juego en su lista de títulos."""
    if plat not in TDB:
        return None
    db, art = TDB[plat]
    if db not in _tdb_cache:
        raw = get(f"https://www.gametdb.com/{db}.txt", {"LANG": "EN"}, binary=True) or b""
        rows = []
        for line in raw.decode("utf-8", "replace").splitlines():
            if " = " in line:
                gid, title = line.split(" = ", 1)
                rows.append((gid.strip(), title.strip()))
        _tdb_cache[db] = rows
    rows = _tdb_cache[db]
    want = norm(name)
    exact = [g for g, t in rows if norm(t) == want]
    near = [g for g, t in rows if g not in exact and similar(re.sub(r"\s*\[.*?\]", "", t), name)]
    for gid in (exact + near)[:6]:
        for kind in ("coverM", "coverHQ", "cover"):
            for region in ("US", "EN", "EU", "ES"):
                for ext in ("jpg", "png"):
                    d = get(f"https://art.gametdb.com/{art}/{kind}/{region}/{gid}.{ext}", binary=True, tries=1)
                    if d and len(d) > 3000:
                        return d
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
                    v = re.sub(r"^(\[\[)?(File|Image):", "", v)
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
    if ar > 1.25 or ar < 0.45 or h < 200:
        raise ValueError(f"no es una portada vertical ({w}x{h})")
    if ar > 0.8:
        # casi cuadrada (cajas de CD, 3DS): entera al ancho, sobre su color de borde, sin ampliarla de más
        px = im.load()
        border = [px[x, y] for x in range(w) for y in (0, 1, h - 2, h - 1)]
        bg = tuple(sum(c[i] for c in border) // len(border) for i in range(3))
        k = W / w
        fg = im.resize((W, max(1, int(h * k))), Image.LANCZOS)
        canvas = Image.new("RGB", (W, H), bg)
        canvas.paste(fg, (0, (H - fg.height) // 2))
        return canvas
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
    buf = io.BytesIO()
    im.save(buf, "JPEG", quality=86)
    data = buf.getvalue()
    # (el nombre lleva un trozo del contenido: si cambia la portada, la app la vuelve a bajar)
    fn = f"{slug}-{hashlib.md5(data).hexdigest()[:6]}.jpg"
    open(os.path.join(IMG, fn), "wb").write(data)
    return fn


def main():
    only_missing = "--solo-faltan" in sys.argv
    index = json.load(open(INDEX)) if os.path.exists(INDEX) else {}
    missing = []
    for name in PC:
        key = norm(name)
        if only_missing and key in index:
            continue
        if name in MS_FIRST:
            data = ms_store_cover(name)
            fn = save(key, data) if data else None
            if fn:
                index[key] = {"file": fn}
                print(f"tienda {name} → {fn}")
                continue
        if name in WIKI_TITLE:
            data = wiki_cover(name, title=WIKI_TITLE[name])
            fn = save(key, data) if data else None
            if fn:
                index[key] = {"file": fn}
                print(f"wiki   {name} → {fn}")
                for a in ALIAS.get(name, []):
                    index[norm(a)] = index[key]
                continue
        if name in STEAM:
            d, n = steam_capsule(STEAM[name])
            found = (d, STEAM[name], n) if d else None
        else:
            found = steam_search(name)
        fn = save(key, found[0]) if found else None
        if fn:
            index[key] = {"file": fn}
            print(f"steam  {name} → {found[1]} ({found[2]})")
        else:
            data = epic_cover(name) or ms_store_cover(MS.get(name, name), by_id=name in MS)
            fn = save(key, data) if data else None
            if fn:
                index[key] = {"file": fn}
                print(f"tienda {name} → {fn}")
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
        data = gametdb_cover(name, plat) or (gametdb_cover(title, plat) if title else None)
        fn = save(f"{plat}-{norm(name)}", data) if data else None
        if not fn:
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
