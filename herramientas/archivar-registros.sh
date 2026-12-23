#!/bin/bash
# Guarda cada sesión de Bridge;Gate de los registros que suben los PCs en servidor/registros-archivo/<PC>/,
# un archivo por arranque (con su hora). puente.log empieza de cero en cada arranque, puede llegar en un
# zip (si es grande) o sin el principio, y trae al empezar lo que faltó por subir de la vez anterior
# («  | …»): todo eso se une aquí. Se borra lo de más de 14 días. Lo lanza cron cada minuto.
RAIZ="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
python3 - "$RAIZ" <<'PY'
import glob, io, os, re, sys, zipfile
raiz = sys.argv[1]
HORA = re.compile(rb"^(\d{4})-(\d\d)-(\d\d)T(\d\d):(\d\d):(\d\d)\.")

def une(destino, lineas):
    """Añade a destino lo que va después de su última línea. False si no es la misma sesión."""
    with open(destino, "rb") as f:
        f.seek(max(0, os.path.getsize(destino) - 20000))
        viejas = [l for l in f.read().splitlines() if HORA.match(l)]
    if not viejas or viejas[-1] not in lineas:
        return False
    resto = lineas[len(lineas) - lineas[::-1].index(viejas[-1]):]
    if resto:
        with open(destino, "ab") as f:
            f.write(b"\n".join(resto) + b"\n")
    return True

for f in glob.glob(os.path.join(raiz, "servidor/registros/*/*.log")):
    try:
        datos = open(f, "rb").read()
        if datos[:2] == b"PK":
            with zipfile.ZipFile(io.BytesIO(datos)) as z:
                datos = z.read(z.namelist()[0])
            # (en el mismo archivo, para no cambiarle el dueño)
            with open(f, "r+b") as g:
                g.write(datos)
                g.truncate()
    except (OSError, zipfile.BadZipFile, IndexError):
        continue  # (a medio subir: la próxima vez)
    if os.path.basename(f) != "puente.log" or not datos:
        continue
    dst = os.path.join(raiz, "servidor/registros-archivo", os.path.basename(os.path.dirname(f)))
    os.makedirs(dst, exist_ok=True)
    sello = os.path.join(dst, ".visto")
    ahora = "%d %d" % (os.stat(f).st_mtime_ns, len(datos))
    try:
        if open(sello).read() == ahora:
            continue
    except OSError:
        pass
    # (la última línea puede estar a medias: solo las enteras)
    todas = datos[:datos.rfind(b"\n") + 1].splitlines()
    previas = [l[4:] for l in todas if l.startswith(b"  | ")]
    lineas = [l for l in todas if not l.startswith((b"  | ", "——".encode()))]
    suyas = [i for i, l in enumerate(lineas) if HORA.match(l)]
    if suyas:
        hechas = sorted(glob.glob(os.path.join(dst, "puente-*.log")), key=os.path.getmtime)
        ultima = hechas[-1] if hechas else None
        if not (ultima and une(ultima, lineas)):
            if ultima and previas:
                une(ultima, previas)
            m = HORA.match(lineas[suyas[0]]).groups()
            nombre = b"puente-%s%s%s-%s%s%s.log" % m
            with open(os.path.join(dst, nombre.decode()), "wb") as g:
                g.write(b"\n".join(lineas) + b"\n")
    with open(sello, "w") as g:
        g.write(ahora)
PY
find "$RAIZ/servidor/registros-archivo" -name 'puente-*.log' -mtime +14 -delete 2>/dev/null
