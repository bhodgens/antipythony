import tarfile, os, io
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with tarfile.open('t4.tar', 'w') as t:
    ti = tarfile.TarInfo('m.txt')
    ti.size = 4
    ti.mode = 0o644
    t.addfile(ti, io.BytesIO(b'data'))
with tarfile.open('t4.tar') as t:
    m = t.getmembers()[0]
    print(m.name, m.size, oct(m.mode), m.isreg())
