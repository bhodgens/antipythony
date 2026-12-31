from pathlib import Path
try:
    Path('/nope/x/y').read_text()
except FileNotFoundError as e:
    print('FileNotFoundError:', e)
try:
    (Path('/etc') / 'hosts').mkdir()
except FileExistsError as e:
    print('FileExistsError:', e)
