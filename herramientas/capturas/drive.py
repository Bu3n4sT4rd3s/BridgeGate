import json,os,sys,time
d=sys.argv[1]; seq=[0]
# (los números de orden siguen donde los dejó el guion anterior con el mismo programa abierto)
try: seq[0]=json.load(open(d+'/estado.json')).get('hecho',0)
except Exception: pass
def orden(c,to=25):
    seq[0]+=1
    open(d+'/orden.tmp','w').write(f"{seq[0]} {c}"); os.replace(d+'/orden.tmp',d+'/orden.txt')
    t=time.time()
    while time.time()-t<to:
        try:
            e=json.load(open(d+'/estado.json'))
            if e.get('hecho',0)>=seq[0]: return e
        except Exception: pass
        time.sleep(0.03)
    raise SystemExit("timeout "+c)
def quieto():
    time.sleep(0.15); t=time.time()
    while True:
        e=orden('nada')
        if not e.get('transicion') or time.time()-t>8: time.sleep(0.9); return orden('nada')
        time.sleep(0.06)
for line in open(sys.argv[2]):
    line=line.strip()
    if not line or line.startswith('#'): continue
    if line=='quieto': e=quieto()
    elif line.startswith('esperar '): time.sleep(int(line.split()[1])/1000); continue
    else: e=orden(line)
    print(line,'->',e.get('pantalla'),round(time.time(),3),flush=True)
