import tarfile, os, io
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with tarfile.open('t5.tar', 'w', format=tarfile.PAX_FORMAT) as t:
    ti = tarfile.TarInfo('p.txt')
    ti.size = 2
    ti.pax_headers = {'comment': 'hi'}
    t.addfile(ti, io.BytesIO(b'ok'))
with tarfile.open('t5.tar') as t:
    print(t.getnames(), t.members[0].pax_headers.get('comment'))
