import os.path as p, os
print(p.expanduser('~').startswith('/'))
print(p.expanduser('~/sub').startswith('/') and p.expanduser('~/sub').endswith('/sub'))
print(p.expanduser('plain'))
print(p.expandvars('$HOME/x') == p.expanduser('~') + '/x')
print(p.getsize('/etc/hosts') > 0)
