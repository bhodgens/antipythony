import zipfile, os
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
data = b'compress me ' * 100
for method in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED):
    fn = f'z{method}.zip'
    try:
        with zipfile.ZipFile(fn, 'w', compression=method) as z:
            z.writestr('data.bin', data)
        with zipfile.ZipFile(fn) as z:
            ok = z.read('data.bin') == data
        print(method, ok)
    except Exception as e:
        print(method, 'ERR', type(e).__name__)
