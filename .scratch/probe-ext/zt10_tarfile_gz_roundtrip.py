import tarfile, os, io
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
try:
    with tarfile.open('t2.tar.gz', 'w:gz') as t:
        ti = tarfile.TarInfo('g.txt')
        ti.size = 3
        t.addfile(ti, io.BytesIO(b'abc'))
    with tarfile.open('t2.tar.gz') as t:
        print(t.getnames(), t.extractfile('g.txt').read())
except Exception as e:
    print('ERR', type(e).__name__)
