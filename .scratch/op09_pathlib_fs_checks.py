from pathlib import Path
print(Path('/etc').is_dir(), Path('/etc/hosts').is_file())
print(Path('/nope/xyz').exists(), Path('/etc/hosts').exists())
print(Path('/etc/hosts').is_dir())
