#!/bin/bash
# gh #382 probe battery: the 4 sweep2 residual faces, byte-exact vs
# /opt/homebrew/bin/python3.14. Run: bash tests/probes/gh382_sweep2_faces.sh <binary>
set -u
BIN=${1:?usage: gh382_sweep2_faces.sh <antipythony-probe-binary>}
ORACLE=/opt/homebrew/bin/python3.14
D=$(mktemp -d)
trap 'rm -rf "$D"' EXIT
cat > "$D/probe.py" <<'EOF'
import sys
print('json dec:', type(json._default_decoder).__name__)
EOF
# residual 1: json type names
cat > "$D/p1.py" <<'EOF'
import json
print(type(json._default_decoder).__name__)
print(type(json._default_encoder).__name__)
EOF
# residual 2: native loader table + builtins dict
cat > "$D/p2.py" <<'EOF'
import sys, _io, errno, time, atexit, gc, marshal, _weakref, io
for n, m in [('sys', sys), ('_io', _io), ('errno', errno), ('time', time), ('atexit', atexit), ('gc', gc), ('marshal', marshal), ('_weakref', _weakref), ('io', io)]:
    print(n, type(m.__loader__).__name__, type(getattr(m, '__builtins__', None)).__name__)
EOF
# residual 3: importlib-family __doc__
cat > "$D/p3.py" <<'EOF'
import importlib, importlib.util, importlib.machinery, importlib._abc, importlib._bootstrap
for m in (importlib, importlib.util, importlib.machinery, importlib._abc, importlib._bootstrap):
    print(m.__name__, repr(m.__doc__))
EOF
# residual 4: __slots__ dict
cat > "$D/p4.py" <<'EOF'
class A:
    __slots__ = {'x': 'doc'}
a = A()
a.x = 5
print(a.x, type(A.x).__name__)
class B:
    __slots__ = {}
print('empty dict accepted')
EOF
fail=0
for p in p1 p2 p3 p4; do
  "$ORACLE" "$D/$p.py" > "$D/$p.oracle" 2>&1; orc=$?
  "$BIN" "$D/$p.py" > "$D/$p.prod" 2>&1; prc=$?
  if [ "$orc" -eq "$prc" ] && cmp -s "$D/$p.oracle" "$D/$p.prod"; then
    echo "gh382/$p: OK"
  else
    echo "gh382/$p: FAIL (oracle rc=$orc, product rc=$prc)"
    diff "$D/$p.oracle" "$D/$p.prod" | head -10
    fail=1
  fi
done
exit $fail
