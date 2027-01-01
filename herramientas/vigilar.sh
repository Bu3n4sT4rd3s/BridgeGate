#!/bin/bash
# Vigilancia de Puente (la usa Claude tras cada publicación y cuando el usuario pide revisar):
#   1. CI: últimas compilaciones (y el final del registro si alguna ha fallado).
#   2. Versiones: la última publicada y la que tiene cada PC.
#   3. Errores nuevos en los registros que suben los PCs (desde la última revisión), agrupados.
#      Los que ya se conocen y no importan están en herramientas/errores-conocidos.txt.
# Uso: herramientas/vigilar.sh [--todo] [--qwen] [--no-guardar]
#   --todo        todos los registros, no solo lo nuevo desde la última vez
#   --qwen        pide a Qwen un diagnóstico corto de cada error nuevo (solo con permiso del usuario)
#   --no-guardar  no marca lo visto (la próxima vez vuelve a salir)
# El informe se guarda en servidor/informes/ y se imprime.
set -e
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
cd "$RAIZ"
# (primero, abrir los registros que hayan llegado comprimidos y archivar cada sesión)
bash herramientas/archivar-registros.sh || true
python3 - "$RAIZ" "$@" <<'PY'
import sys, os, re, json, glob, subprocess, time, datetime, io, stat, zipfile
raiz = sys.argv[1]; opts = set(sys.argv[2:])
todo, usar_qwen, guardar = "--todo" in opts, "--qwen" in opts, "--no-guardar" not in opts
# (fuera de servidor/datos: ahí escribe el contenedor, y esto lo hace root)
estado_p = os.path.join(raiz, "servidor/vigilar.json")
try:
    estado = json.load(open(estado_p if os.path.exists(estado_p) else os.path.join(raiz, "servidor/datos/vigilar.json")))
except Exception:
    estado = {}
out = []
def p(s=""): out.append(s)

def sh(cmd):
    try:
        return subprocess.run(cmd, shell=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True, timeout=120).stdout
    except Exception as e:
        return f"(no se pudo: {e})"

def pregunta(texto):
    try:
        return subprocess.run(["/root/qwen/preguntar.sh", texto], stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True, timeout=120).stdout
    except Exception as e:
        return f"(no se pudo: {e})"

def leer(ruta, tope=50_000_000):
    """Un registro subido (en claro o en zip). Lo escribe el contenedor: ni enlaces ni zips sin fin."""
    fd = os.open(ruta, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as f:
        if not stat.S_ISREG(os.fstat(f.fileno()).st_mode):
            raise OSError("no es un archivo")
        datos = f.read(tope)
    if datos[:2] == b"PK":
        with zipfile.ZipFile(io.BytesIO(datos)) as z, z.open(z.namelist()[0]) as g:
            datos = g.read(tope)
    return datos

ahora = datetime.datetime.now().strftime("%Y-%m-%d %H:%M")
p(f"# Vigilancia de Puente · {ahora}")

# ---- 1. CI
p("\n## CI")
runs = sh("gh run list -L 5 --json databaseId,status,conclusion,displayTitle,createdAt 2>/dev/null")
fallos = []
try:
    for r in json.loads(runs or "[]"):
        est = r["conclusion"] or r["status"]
        marca = "✅" if est == "success" else ("⏳" if r["status"] != "completed" else "❌")
        p(f"- {marca} {r['createdAt'][:16]} · {est} · {r['displayTitle'][:90]}")
        if r["status"] == "completed" and r["conclusion"] not in ("success", "cancelled", "skipped"):
            fallos.append(r["databaseId"])
except Exception:
    p("- (no se pudo leer el CI)")
for rid in fallos[:1]:
    p(f"\n### Registro del fallo (run {rid})\n```")
    p("\n".join(sh(f"gh run view {rid} --log-failed 2>/dev/null").splitlines()[-40:]))
    p("```")

# ---- 2. Versiones
p("\n## Versiones")
pub = sh(f"grep publicada {raiz}/servidor/actualizaciones.log | tail -1").strip()
ultima = re.search(r"compilación (\d+)", pub)
ultima = int(ultima.group(1)) if ultima else None
p(f"- Última publicada: {ultima} ({pub[:25]})")
# (nombres de los PCs por id: en servidor/nombres-pcs.json, fuera del repo)
try:
    nombres = json.load(open(f"{raiz}/servidor/nombres-pcs.json"))
except Exception:
    nombres = {}
for d in sorted(glob.glob(f"{raiz}/servidor/registros/*/")):
    dev = os.path.basename(d.rstrip("/"))
    v = None
    try:
        m = re.search(rb"(?m)^\d{4}-\S+ +INFO Puente v[\d.]+\.(\d+)", leer(os.path.join(d, "puente.log"))[:20000])
        v = int(m.group(1)) if m else None
    except Exception:
        pass
    edad = ""
    try:
        edad = f" · registro subido hace {int((time.time() - os.path.getmtime(os.path.join(d, 'puente.log'))) / 60)} min"
    except Exception:
        pass
    aviso = "" if v is None or ultima is None or v >= ultima else "  ⚠ no tiene la última"
    p(f"- {nombres.get(dev, dev)}: {v}{edad}{aviso}")
    for cap in sorted(glob.glob(os.path.join(d, "puente-capturas-*.jpg"))):
        mins = int((time.time() - os.path.getmtime(cap)) / 60)
        p(f"  - 🎞 {os.path.basename(cap)} (hace {mins} min): {cap}")

# ---- 3. Errores nuevos
conocidos = []
try:
    for l in open(os.path.join(raiz, "herramientas/errores-conocidos.txt"), encoding="utf-8"):
        l = l.strip()
        if l and not l.startswith("#"):
            conocidos.append(re.compile(l))
except FileNotFoundError:
    pass
ts_re = re.compile(r"^(\d{4}-\d\d-\d\dT[\d:.]+Z)\s+(ERROR|WARN|INFO|DEBUG)\s+(.*)$")
grave = re.compile(r"panicked|0xc0000005|access violation|stack overflow|FALLO", re.I)
def firma(t):
    t = re.sub(r"0x[0-9a-fA-F]+|[0-9a-f]{8,}", "#", t)
    t = re.sub(r"\d+", "N", t)
    return t[:160]
grupos = {}
nuevo_estado = dict(estado)
for d in sorted(glob.glob(f"{raiz}/servidor/registros/*/")):
    dev = os.path.basename(d.rstrip("/"))
    for f in sorted(glob.glob(os.path.join(d, "*.log"))):
        clave = f"{dev}/{os.path.basename(f)}"
        desde = "" if todo else estado.get(clave, "")
        ultimo = desde
        try:
            datos = leer(f).replace(b"\x00", b"").decode("utf-8", "replace")
        except Exception:
            continue
        for l in datos.splitlines():
            m = ts_re.match(l)
            if not m:
                # (el diagnóstico no lleva hora: sus FALLO cuentan si el archivo es nuevo)
                if os.path.basename(f) == "puente-diagnostico.log" and l.startswith("FALLO") and (todo or os.path.getmtime(f) > estado.get(clave + "#mtime", 0)):
                    g = grupos.setdefault(("FALLO", firma(l)), {"n": 0, "pcs": set(), "ej": l, "hora": ""})
                    g["n"] += 1; g["pcs"].add(nombres.get(dev, dev))
                continue
            t, nivel, msg = m.groups()
            if t <= desde:
                continue
            ultimo = max(ultimo, t)
            if nivel in ("ERROR", "WARN") or grave.search(msg):
                if any(c.search(msg) for c in conocidos):
                    continue
                g = grupos.setdefault((nivel, firma(msg)), {"n": 0, "pcs": set(), "ej": msg, "hora": t})
                g["n"] += 1; g["pcs"].add(nombres.get(dev, dev)); g["hora"] = t
        nuevo_estado[clave] = ultimo
        if os.path.basename(f) == "puente-diagnostico.log":
            nuevo_estado[clave + "#mtime"] = os.path.getmtime(f)

p("\n## Errores nuevos" + (" (todos)" if todo else " desde la última revisión"))
if not grupos:
    p("- Ninguno. ✅")
orden = sorted(grupos.items(), key=lambda kv: (kv[0][0] != "ERROR" and kv[0][0] != "FALLO", -kv[1]["n"]))
for (nivel, _), g in orden[:40]:
    p(f"- **{nivel}** ×{g['n']} · {', '.join(sorted(g['pcs']))} · último {g['hora'][11:19]}\n  `{g['ej'][:220]}`")
    if usar_qwen:
        # (sin shell: el texto sale de un registro que sube otro PC)
        r = pregunta(
            "Eres un ingeniero de Windows. En 2 frases en español: qué significa este error de un programa de streaming de juegos (Rust, D3D11, FFmpeg, WinRT) y si es grave. No inventes código.\n\n" + g["ej"][:400])
        p("  > Qwen: " + " ".join(r.split())[:400])

informe = "\n".join(out)
print(informe)
if guardar:
    os.makedirs(os.path.join(raiz, "servidor/informes"), exist_ok=True)
    nombre = datetime.datetime.now().strftime("vigilancia-%Y%m%d-%H%M.md")
    open(os.path.join(raiz, "servidor/informes", nombre), "w").write(informe)
    os.makedirs(os.path.dirname(estado_p), exist_ok=True)
    json.dump(nuevo_estado, open(estado_p, "w"), indent=1)
PY
