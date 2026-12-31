import tarfile, os, io
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with tarfile.open('t1.tar', 'w') as t:
    ti = tarfile.TarInfo('a.txt')
    ti.size = 5
    t.addfile(ti, io.BytesIO(b'hello'))
    ti2 = tarfile.TarInfo('dir/b.txt')
    ti2.size = 5
    t.addfile(ti2, io.BytesIO(b'world'))
with tarfile.open('t1.tar') as t:
    print(t.getnames())
    print(t.getmember('a.txt').size, t.extractfile('a.txt').read())
