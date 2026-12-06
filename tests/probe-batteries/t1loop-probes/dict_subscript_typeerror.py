# Probe 6: d[unhashable] raising TypeError mid-loop.
# A list key is unhashable -> TypeError from dict subscript on iteration 3.
# Expected output under CPython 3.14.7 (truth table):
#   pre-error hit: 30
#   error type: TypeError
#   unhashable key was: ['ghost']
#   loop completed via exception: yes

def main():
    d = {"a": 10, "b": 20, "c": 30}
    keys = ["a", "b", ["ghost"], "c"]
    hit = 0
    err_type = None
    bad_key = None
    try:
        for k in keys:
            hit += d[k]
    except TypeError as e:
        err_type = type(e).__name__
        bad_key = keys[2]
        print("pre-error hit:", hit)
        print("error type:", err_type)
        print("unhashable key was:", bad_key)
        print("loop completed via exception: yes")
    else:
        print("NO ERROR (hit =", hit, ") — unexpected for this probe")


main()
