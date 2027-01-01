#!/bin/bash
# Guarda cada sesión de Bridge;Gate de los registros que suben los PCs en servidor/registros-archivo/<PC>/,
# un archivo por arranque (con su hora). puente.log empieza de cero en cada arranque, puede llegar en un
# zip (si es grande) o sin el principio, y trae al empezar lo que faltó por subir de la vez anterior
# («  | …»): todo eso se une aquí. Se borra lo de más de 14 días. Lo lanza cron cada minuto.
RAIZ="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
python3 - "$RAIZ" <<'PY'
import glob, io, os, re, stat, sys, zipfile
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

TOPE = 50_000_000  # (un zip de 1 MB puede abrirse en varios GB)

def leer(f):
    """(datos, mtime). Esas carpetas las escribe el contenedor y esto corre como root: no se sigue
    ningún enlace (ni la carpeta ni el archivo) y no se escribe nada en ellas."""
    d = os.open(os.path.dirname(f), os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        fd = os.open(os.path.basename(f), os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=d)
    finally:
        os.close(d)
    with os.fdopen(fd, "rb") as g:
        st = os.fstat(g.fileno())
        if not stat.S_ISREG(st.st_mode):
            raise OSError("no es un archivo")
        datos = g.read(TOPE)
    if datos[:2] == b"PK":
        with zipfile.ZipFile(io.BytesIO(datos)) as z, z.open(z.namelist()[0]) as g:
            datos = g.read(TOPE)
    return datos, st.st_mtime_ns

for f in glob.glob(os.path.join(raiz, "servidor/registros/*/puente.log")):
    try:
        datos, mtime = leer(f)
    except Exception:
        continue  # (a medio subir, o malo: los demás siguen)
    if not datos:
        continue
    dst = os.path.join(raiz, "servidor/registros-archivo", os.path.basename(os.path.dirname(f)))
    os.makedirs(dst, exist_ok=True)
    sello = os.path.join(dst, ".visto")
    ahora = "%d %d" % (mtime, len(datos))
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
