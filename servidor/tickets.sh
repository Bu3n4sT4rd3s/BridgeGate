#!/bin/bash
# Tickets de soporte de Puente (los abre cada usuario desde Ajustes › Ayuda).
#   ./tickets.sh                 lista (abiertos primero)
#   ./tickets.sh ver T0001       el ticket con sus mensajes (y dónde está el diagnóstico)
#   ./tickets.sh responder T0001 "texto"
#   ./tickets.sh cerrar T0001
#   ./tickets.sh claude          los que el admin ha enviado a Claude desde el panel (con su nota)
#   ./tickets.sh hecho T0001     quitarle la marca de Claude
# El servidor lee los archivos en cada petición: la respuesta le llega al usuario sin reiniciar nada.
DIR="$(cd "$(dirname "$0")" && pwd)/datos/tickets"
python3 - "$DIR" "$@" <<'PY'
import sys, json, os, time, glob
d = sys.argv[1]; args = sys.argv[2:]
# (esa carpeta la escribe el contenedor y esto corre como root: sin seguir enlaces)
def lee(p):
    with os.fdopen(os.open(p, os.O_RDONLY | os.O_NOFOLLOW)) as f: return json.load(f)
def load(i):
    return lee(os.path.join(d, f"{i}.json"))
def save(t):
    p = os.path.join(d, f"{t['id']}.json"); tmp = p + f".tmp{os.getpid()}"
    with os.fdopen(os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o644), "w") as f: json.dump(t, f, ensure_ascii=False, indent=2)
    os.replace(tmp, p)
def ago(ts):
    s = int(time.time()) - ts
    return f"hace {s//86400} d" if s >= 86400 else f"hace {s//3600} h" if s >= 3600 else f"hace {s//60} min"
if not args:
    ts = [lee(p) for p in glob.glob(os.path.join(d, "T*.json"))]
    order = {"abierto": 0, "respondido": 1, "cerrado": 2}
    ts.sort(key=lambda t: (order.get(t["status"], 3), -t["created"]))
    if not ts: print("No hay tickets.")
    for t in ts:
        last = t["messages"][-1]
        mark = "★" if t.get("claude") else " "
        print(f"{mark}{t['id']}  {t['status']:<10}  {t['user']:<16} {t['category']:<28} {ago(t['created']):<11} último: {last['from']} «{last['text'][:50]}»")
elif args[0] == "ver":
    t = load(args[1])
    print(f"{t['id']} · {t['status']} · {t['user']} (PC {t['device']}) · {t['category']} · {ago(t['created'])}")
    for m in t["messages"]:
        print(f"\n[{m['from']} · {ago(m['ts'])}]\n{m['text']}")
    diag = os.path.join(d, f"{t['id']}-diag.txt")
    if os.path.exists(diag): print(f"\nDiagnóstico: {diag}")
    logs = os.path.join(os.path.dirname(os.path.dirname(d)), "registros", t["device"])
    if os.path.isdir(logs): print(f"Registros del PC: {logs}")
elif args[0] == "responder" and len(args) >= 3:
    t = load(args[1])
    t["messages"].append({"from": "soporte", "text": args[2], "ts": int(time.time())})
    t["status"] = "respondido"; save(t); print(f"Respondido {t['id']}.")
elif args[0] == "cerrar":
    t = load(args[1]); t["status"] = "cerrado"; save(t); print(f"Cerrado {t['id']}.")
elif args[0] == "claude":
    ts = [lee(p) for p in glob.glob(os.path.join(d, "T*.json"))]
    ts = [t for t in ts if t.get("claude")]
    if not ts: print("Nada enviado a Claude.")
    for t in sorted(ts, key=lambda t: t["created"]):
        print(f"{t['id']}  {t['status']:<10} {t['user']:<16} {t['category']:<28} nota: «{t.get('claude_note','')}»")
elif args[0] == "hecho":
    t = load(args[1]); t["claude"] = False; save(t); print(f"{t['id']} sin marca de Claude.")
else:
    print(__doc__ or "uso: tickets.sh [ver|responder|cerrar] ID [texto]")
PY
