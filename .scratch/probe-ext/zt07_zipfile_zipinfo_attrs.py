import zipfile, os, time
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with zipfile.ZipFile('z7.zip', 'w') as z:
    z.writestr('i.txt', 'data')
with zipfile.ZipFile('z7.zip') as z:
    i = z.getinfo('i.txt')
    print(i.filename, i.compress_size == i.file_size, i.is_dir())
    print(i.create_system in (0, 3))
    print(isinstance(i.ZIP64_EXTRA if hasattr(i, 'ZIP64_EXTRA') else 0, int))
