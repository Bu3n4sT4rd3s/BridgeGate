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
import sys, json, os, re, stat, time
d = sys.argv[1]; args = sys.argv[2:]
# Esa carpeta la escribe el contenedor y esto corre como root: la carpeta se abre una vez, sin seguir
# enlaces, todo va relativo a ella, y el número de ticket es siempre el pedido, nunca el de dentro del
# archivo (con «../» ahí dentro se escribía en cualquier sitio).
ID = re.compile(r"T[0-9]{1,9}")
try:
    DIR = os.open(d, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
except OSError as e:
    sys.exit(f"No se puede abrir la carpeta de tickets: {e}")
def numero(i):
    if not ID.fullmatch(i): sys.exit(f"Número de ticket no válido: {i!r}")
    return i
def lee(nombre):
    with os.fdopen(os.open(nombre, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=DIR)) as f:
        if not stat.S_ISREG(os.fstat(f.fileno()).st_mode): raise OSError("no es un archivo")
        return json.loads(f.read(5_000_000))
def load(i):
    t = lee(f"{numero(i)}.json"); t["id"] = i
    return t
def todos():
    out = []
    for n in sorted(os.listdir(DIR)):
        if n.endswith(".json") and ID.fullmatch(n[:-5]):
            try: out.append(load(n[:-5]))
            except Exception as e: print(f"({n}: no se puede leer: {e})", file=sys.stderr)
    return out
def save(i, t):
    p = f"{numero(i)}.json"; tmp = f"{p}.tmp{os.getpid()}"; t["id"] = i
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o644, dir_fd=DIR)
    with os.fdopen(fd, "w") as f: json.dump(t, f, ensure_ascii=False, indent=2)
    os.replace(tmp, p, src_dir_fd=DIR, dst_dir_fd=DIR)
def ago(ts):
    s = int(time.time()) - ts
    return f"hace {s//86400} d" if s >= 86400 else f"hace {s//3600} h" if s >= 3600 else f"hace {s//60} min"
if not args:
    ts = todos()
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
    diag = f"{args[1]}-diag.txt"
    if diag in os.listdir(DIR): print(f"\nDiagnóstico: {os.path.join(d, diag)}")
    if re.fullmatch(r"[A-Z2-9]{4}(-[A-Z2-9]{4}){3}", str(t["device"])):
        logs = os.path.join(os.path.dirname(os.path.dirname(d)), "registros", t["device"])
        if os.path.isdir(logs): print(f"Registros del PC: {logs}")
elif args[0] == "responder" and len(args) >= 3:
    t = load(args[1])
    t["messages"].append({"from": "soporte", "text": args[2], "ts": int(time.time())})
    t["status"] = "respondido"; save(args[1], t); print(f"Respondido {t['id']}.")
elif args[0] == "cerrar":
    t = load(args[1]); t["status"] = "cerrado"; save(args[1], t); print(f"Cerrado {t['id']}.")
elif args[0] == "claude":
    ts = todos()
    ts = [t for t in ts if t.get("claude")]
    if not ts: print("Nada enviado a Claude.")
    for t in sorted(ts, key=lambda t: t["created"]):
        print(f"{t['id']}  {t['status']:<10} {t['user']:<16} {t['category']:<28} nota: «{t.get('claude_note','')}»")
elif args[0] == "hecho":
    t = load(args[1]); t["claude"] = False; save(args[1], t); print(f"{t['id']} sin marca de Claude.")
else:
    print(__doc__ or "uso: tickets.sh [ver|responder|cerrar] ID [texto]")
PY
