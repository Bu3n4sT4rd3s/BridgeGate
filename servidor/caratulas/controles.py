#!/usr/bin/env python3
"""Catálogo de controles por juego → img/controles.json (lo publica publicar.sh).

Clave = la misma que `profile::catalog_key` de la app (y `console:clave` para consolas).
Por cada juego:
- mando: "completo" | "parcial" | "no" (Steam: categorías Full/Partial Controller Support)
- local: hay multijugador en el mismo PC (Steam: Shared/Split Screen)
- acciones: botón del mando (nombres de controls::outputs) → qué hace (a mano, juegos conocidos)
- teclado: tecla del J1 → qué hace (a mano)
- nota: consejo para jugar con un J2

Uso: python3 controles.py   (tarda ~10 min por los límites de Steam; guarda caché en img/.steam_ctl.json)
"""
import json
import os
import time
import urllib.parse
import urllib.request

import juegos
from construir import norm, similar, UA

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "img", "controles.json")
CACHE = os.path.join(HERE, "img", ".steam_ctl.json")


def key(s):
    # igual que catalog_key (Rust): minúsculas, sin acentos ni símbolos
    return norm(s)


def get(url):
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    for i in range(4):
        try:
            with urllib.request.urlopen(req, timeout=20) as r:
                return json.loads(r.read())
        except Exception as e:
            if "429" in str(e) or "403" in str(e):
                time.sleep(60 * (i + 1))
            else:
                time.sleep(3)
    return None


def steam_id(name):
    if name in juegos.STEAM:
        return juegos.STEAM[name]
    d = get("https://store.steampowered.com/api/storesearch/?" + urllib.parse.urlencode({"term": name, "cc": "es", "l": "spanish"}))
    for it in (d or {}).get("items", []):
        if it.get("type") == "app" and similar(name, it["name"]):
            return it["id"]
    return None


def steam_info(appid):
    d = get(f"https://store.steampowered.com/api/appdetails?appids={appid}&l=english")
    data = ((d or {}).get(str(appid)) or {}).get("data") or {}
    cats = {c.get("id") for c in data.get("categories", [])}
    mando = "completo" if 28 in cats else "parcial" if 18 in cats else ""
    local = bool(cats & {24, 37, 39})  # Shared/Split Screen, ... PvP, ... Co-op
    return {"mando": mando, "local": local}


# --- A mano: controles por defecto (mando Xbox) de juegos muy jugados en local.
A = {
    "Brawlhalla": {
        "acciones": {"A": "Saltar", "X": "Ataque ligero", "B": "Ataque pesado", "Y": "Coger / lanzar arma", "RT": "Esquivar", "LT": "Esquivar", "RB": "Burla", "Start": "Menú / unirse", "LS↑": "Saltar / apuntar arriba", "LS↓": "Bajar / apuntar abajo"},
        "teclado": {"W": "Saltar", "A": "Izquierda", "D": "Derecha", "S": "Abajo", "Espacio": "Saltar", "J": "Ataque ligero", "K": "Ataque pesado", "L": "Esquivar", "H": "Coger / lanzar arma"},
        "nota": "Cada mando nuevo es un jugador: el J2 entra pulsando un botón en la selección de personaje.",
    },
    "Rocket League": {
        "acciones": {"RT": "Acelerar", "LT": "Frenar / marcha atrás", "A": "Saltar", "B": "Turbo", "X": "Derrape", "Y": "Cámara de balón", "LS←": "Girar", "LS→": "Girar", "RS↑": "Mirar", "Start": "Menú"},
        "teclado": {"W": "Acelerar", "S": "Frenar", "A": "Girar izquierda", "D": "Girar derecha", "Clic der.": "Saltar", "Clic izq.": "Turbo", "Mayús": "Derrape", "Espacio": "Cámara de balón"},
        "nota": "Pantalla partida: el J2 pulsa Start en el menú principal para unirse.",
    },
    "EA SPORTS FC 25": "fc",
    "EA SPORTS FC 26": "fc",
    "EA SPORTS FC 24": "fc",
    "FIFA 23": "fc",
    "Cuphead": {
        "acciones": {"A": "Saltar / parry", "X": "Disparar", "B": "Súper", "Y": "Cambiar arma", "RB": "Fijar", "LB": "Esprint", "Start": "Pausa"},
        "teclado": {"Z": "Saltar", "X": "Disparar", "V": "Súper", "Mayús": "Esprint", "Tab": "Cambiar arma", "C": "Fijar"},
        "nota": "El J2 se une pulsando un botón de su mando en el mapa.",
    },
    "Overcooked! 2": {
        "acciones": {"A": "Coger / soltar", "X": "Usar / cortar / lanzar", "RT": "Correr", "B": "Emote", "Start": "Pausa"},
        "teclado": {"Espacio": "Coger / soltar", "Ctrl": "Usar / cortar", "Alt": "Correr"},
        "nota": "Cada mando es un cocinero. También se puede compartir un mando (mitad cada uno) desde el menú.",
    },
    "Moving Out": {"acciones": {"A": "Coger / soltar", "X": "Lanzar", "B": "Saltar", "Start": "Pausa"}, "nota": "Cada mando es un jugador."},
    "It Takes Two": {"acciones": {"A": "Saltar", "B": "Agacharse / deslizar", "X": "Interactuar", "Y": "Cancelar", "RT": "Habilidad", "LT": "Apuntar", "Start": "Pausa"}, "nota": "Pantalla partida: el J1 con teclado y el J2 con mando funcionan bien."},
    "Gang Beasts": {"acciones": {"A": "Saltar", "X": "Puño izq.", "B": "Puño der.", "LT": "Agarrar izq.", "RT": "Agarrar der.", "Y": "Cabezazo", "Start": "Unirse"}},
    "Street Fighter 6": "lucha",
    "Tekken 8": {"acciones": {"X": "Puño izq.", "Y": "Puño der.", "A": "Patada izq.", "B": "Patada der.", "Start": "Pausa"}, "nota": "En Versus, el J2 elige su mando en la selección de lado."},
    "Mortal Kombat 1": {"acciones": {"X": "Puño delantero", "Y": "Puño trasero", "A": "Patada delantera", "B": "Patada trasera", "RT": "Bloquear", "RB": "Lanzar Kameo", "Start": "Pausa"}},
    "Lethal League Blaze": {"acciones": {"X": "Golpear", "A": "Saltar", "B": "Bunt", "RT": "Agarrar", "Start": "Unirse"}},
    "Minecraft": {"acciones": {"A": "Saltar", "RT": "Atacar / romper", "LT": "Usar / colocar", "X": "Inventario / crafteo", "Y": "Inventario", "LB": "Objeto anterior", "RB": "Objeto siguiente", "LS": "Correr", "RS": "Agacharse"}, "nota": "Java no admite mando sin mods; Bedrock sí (pantalla partida solo en consolas)."},
    "Stardew Valley": {"acciones": {"A": "Acción / revisar", "X": "Usar herramienta", "B": "Menú", "Y": "Crafteo", "LB": "Objeto anterior", "RB": "Objeto siguiente", "Start": "Diario"}, "nota": "Pantalla partida (cooperativo local): el J2 se une desde el menú del juego."},
    "Terraria": {"acciones": {"A": "Saltar", "RT": "Usar objeto", "LT": "Interactuar", "Y": "Inventario", "X": "Gancho", "LB": "Objeto anterior", "RB": "Objeto siguiente"}},
    "Hollow Knight": {"acciones": {"A": "Saltar", "X": "Atacar", "B": "Hechizo / curar", "RT": "Dash", "LT": "Super dash", "Y": "Mapa rápido"}},
    "Fall Guys": {"acciones": {"A": "Saltar", "X": "Lanzarse", "RT": "Agarrar", "B": "Emote"}},
}
SHARED = {
    "fc": {
        "acciones": {"A": "Pase corto / cambiar jugador", "B": "Pase alto / centro / entrada", "X": "Tiro / entrada a ras", "Y": "Pase al hueco / salida del portero", "RT": "Esprint", "LT": "Regate lento / contener", "RB": "Toque de precisión / presión", "LB": "Pedir apoyo / cambiar jugador", "RS↑": "Filigranas", "Start": "Pausa"},
        "nota": "En Saque inicial, el J2 mueve su mando al lado de su equipo. El teclado cuenta como un mando más.",
    },
    "lucha": {
        "acciones": {"X": "Puño ligero", "Y": "Puño medio", "RB": "Puño fuerte", "A": "Patada ligera", "B": "Patada media", "RT": "Patada fuerte", "LB": "Drive Parry", "LT": "Drive Impact", "Start": "Pausa"},
        "nota": "Controles clásicos. En Versus, cada lado elige su mando.",
    },
}

# Consolas (emuladores): consejo para el J2 y nombres de botones de Switch/GameCube.
CONSOLE_NOTE = {
    "switch": {
        "nota": "Emulador de Switch (Eden, Yuzu, Ryujinx…): en Configurar → Controles → Jugador 2, elige el mando «Xbox 360 Controller» del J2. Ojo: la A de Switch es la B de Xbox.",
        "acciones": {"A": "B de Switch", "B": "A de Switch", "X": "Y de Switch", "Y": "X de Switch", "LB": "L", "RB": "R", "LT": "ZL", "RT": "ZR", "Start": "+", "Back": "−"},
    },
    "wii": {"nota": "Dolphin: en Mandos → Wiimote 2 (o mando de GameCube 2), elige el mando XInput del J2.", "acciones": {}},
    "gamecube": {"nota": "Dolphin: en Mandos → Puerto 2 de GameCube, elige el mando XInput del J2.", "acciones": {"A": "A", "X": "B", "B": "X", "Y": "Y", "RB": "Z", "LT": "L", "RT": "R", "Start": "Start"}},
    "ps2": {"nota": "PCSX2: en Ajustes → Mandos → Puerto 2, elige el mando XInput del J2.", "acciones": {"A": "Cruz", "B": "Círculo", "X": "Cuadrado", "Y": "Triángulo", "LB": "L1", "RB": "R1", "LT": "L2", "RT": "R2"}},
    "3ds": {"nota": "La 3DS es de un solo jugador por consola.", "acciones": {}},
}


def main():
    cache = json.load(open(CACHE)) if os.path.exists(CACHE) else {}
    out = {}
    for name in juegos.PC:
        k = key(name)
        if name not in cache:
            sid = steam_id(name)
            cache[name] = {"id": sid, **(steam_info(sid) if sid else {"mando": "", "local": False})}
            json.dump(cache, open(CACHE, "w"))
            time.sleep(1.6)
        e = {"mando": cache[name].get("mando", ""), "local": cache[name].get("local", False)}
        a = A.get(name)
        if isinstance(a, str):
            a = SHARED[a]
        if a:
            e.update({kk: v for kk, v in a.items()})
            e.setdefault("mando", "completo")
        if e["mando"] or e.get("acciones") or e["local"]:
            out[k] = e
    for name, console, _ in juegos.CONSOLE:
        c = CONSOLE_NOTE.get(console)
        if c:
            out[f"{console}:{key(name)}"] = {"mando": "completo", "local": True, **c}
    # nombres alternativos (los mismos alias que las carátulas)
    for real, aliases in getattr(juegos, "ALIAS", {}).items():
        for alias in aliases:
            if key(real) in out and key(alias) not in out:
                out[key(alias)] = out[key(real)]
    for k in list(out):
        if not out[k].get("acciones"):
            out[k].pop("acciones", None)
    json.dump(out, open(OUT, "w"), ensure_ascii=False, separators=(",", ":"))
    print(f"controles: {len(out)} juegos ({sum(1 for v in out.values() if v.get('acciones'))} con acciones)")


if __name__ == "__main__":
    main()
