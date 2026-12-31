import tarfile, os, io
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
for mode, fn in (('w', 'c.tar'), ('w:gz', 'c.tar.gz'), ('w:bz2', 'c.tar.bz2'), ('w:xz', 'c.tar.xz')):
    try:
        with tarfile.open(fn, mode) as t:
            ti = tarfile.TarInfo('f')
            ti.size = 2
            t.addfile(ti, io.BytesIO(b'ok'))
        with tarfile.open(fn) as t:
            print(mode, t.extractfile('f').read())
    except Exception as e:
        print(mode, 'ERR', type(e).__name__)
