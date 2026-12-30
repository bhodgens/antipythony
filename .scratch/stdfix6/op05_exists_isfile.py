import os.path as p, os
print(p.exists('/etc/hosts'), p.exists('/no/such/path/xyz'))
print(p.isfile('/etc/hosts'), p.isdir('/etc'))
d = p.join(p.getcwd(), 'probetmpdir')
os.makedirs(d, exist_ok=True)
print(p.isdir(d), p.isfile(d))
os.rmdir(d)
