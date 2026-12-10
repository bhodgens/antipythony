import subprocess
import json
import os
import tempfile

BIN = "/Volumes/tmp/wt-stdlib-fix/target-r20/release/antipythony"
SNIPPETS = {
    "uuid3": (
        "import uuid\n"
        "print(str(uuid.uuid3(uuid.NAMESPACE_DNS, 'python.org')))\n"
        "print(str(uuid.uuid5(uuid.NAMESPACE_DNS, 'python.org')))\n"
        "print(uuid.UUID(int=0))"
    ),
    "shlex split": (
        "import shlex\n"
        "print(shlex.split('echo \"a b\"  c'))\n"
        "print(repr(shlex.quote(\"it's\")))"
    ),
    "zipfile names": (
        "import zipfile, os\n"
        "p = '/tmp/ztest_repro.zip'\n"
        "z = zipfile.ZipFile(p, 'w')\n"
        "z.writestr('a.txt', 'hello')\n"
        "z.close()\n"
        "z2 = zipfile.ZipFile(p)\n"
        "print(z2.namelist(), z2.read('a.txt'))"
    ),
    "pickle roundtrip": (
        "import pickle\n"
        "d = {'a': [1, 2, 3], 'b': (4, 5)}\n"
        "print(pickle.loads(pickle.dumps(d)) == d)\n"
        "print(pickle.HIGHEST_PROTOCOL > 2)"
    ),
    "configparser basic": (
        "import configparser\n"
        "c = configparser.ConfigParser()\n"
        "c.read_string('[s]\\nk = v\\n')\n"
        "print(c['s']['k'], dict(c['s']))"
    ),
    "fractions frac": (
        "from fractions import Fraction\n"
        "print(Fraction(3, 6), Fraction(1, 3) + Fraction(1, 6))\n"
        "print(float(Fraction(1, 4)))"
    ),
    "signal consts": (
        "import signal\n"
        "print(signal.SIGINT != 0, callable(signal.getsignal(signal.SIGINT)))\n"
        "print(signal.Signals.SIGTERM.name)"
    ),
}

# run under behavior_env.py exactly like the sweep did
env_base = dict(os.environ)
env_base["PYTHONPATH"] = ""

for name, code in SNIPPETS.items():
    sp = tempfile.NamedTemporaryFile("w", suffix=".py", delete=False)
    sp.write(code)
    sp.close()
    env = dict(env_base)
    env["AP_PROBE_SNIPPET"] = sp.name

    orc = subprocess.run(["python3.14", "/Volumes/tmp/wt-stdlib-sweep/.scratch/behavior_env.py"],
                         capture_output=True, text=True, timeout=60, env=env, cwd="/Volumes/tmp")
    try:
        apc = subprocess.run([BIN, "run", "/Volumes/tmp/wt-stdlib-sweep/.scratch/behavior_env.py"],
                             capture_output=True, text=True, timeout=60, env=env, cwd="/Volumes/tmp")
    except subprocess.TimeoutExpired:
        apc = None

    def parse(r):
        if r is None:
            return "TIMEOUT"
        try:
            return json.loads(r.stdout)
        except Exception:
            return {"probe-failure": r.stderr[-300:]}

    print(f"--- {name} ---")
    print(f"oracle: {parse(orc)}")
    print(f"ap:     {parse(apc)}")
    os.unlink(sp.name)
