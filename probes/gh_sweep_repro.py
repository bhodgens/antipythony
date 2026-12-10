import sys

def run(name, fn):
    try:
        fn()
        sys.stdout.write("%s: OK\n" % name)
    except BaseException as e:
        sys.stdout.write("%s: %s: %s\n" % (name, type(e).__name__, e))

def t_uuid3():
    import uuid
    sys.stdout.write(str(uuid.uuid3(uuid.NAMESPACE_DNS, "python.org")) + "\n")

def t_shlex():
    import shlex
    sys.stdout.write(repr(shlex.split("echo 'a b' c")) + "\n")

def t_zipfile():
    import io, zipfile
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr("a.txt", "hello")
    with zipfile.ZipFile(buf) as z:
        print(z.namelist(), z.read("a.txt"))

def t_pickle():
    import pickle
    pb = pickle.PickleBuffer(b"xyz")
    sys.stdout.write(repr(pb.getbuffer()) + "\n")

def t_configparser():
    import configparser
    c = configparser.ConfigParser()
    c.read_string("[s]\nk = v\n")
    sys.stdout.write("v %s\n" % c["s"])

def t_fractions():
    from fractions import Fraction
    sys.stdout.write("%s %s\n%s\n" % (Fraction(1, 2), float(Fraction(1, 2)), Fraction("0.25")))

def t_signal():
    import signal
    sys.stdout.write("%s %s\n%s\n" % (signal.SIGTERM == signal.Signals.SIGTERM, int(signal.SIGINT) == 2, signal.Signals(15).name))

run("uuid3", t_uuid3)
run("shlex", t_shlex)
run("zipfile", t_zipfile)
run("pickle", t_pickle)
run("configparser", t_configparser)
run("fractions", t_fractions)
run("signal", t_signal)
