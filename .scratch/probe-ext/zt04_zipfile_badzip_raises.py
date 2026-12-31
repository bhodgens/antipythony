import zipfile, os
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with open('bad.zip', 'wb') as f:
    f.write(b'not a zip at all')
try:
    zipfile.ZipFile('bad.zip')
except zipfile.BadZipFile as e:
    print('BadZipFile:', e)
