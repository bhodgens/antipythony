# Probe 5: consumed-iterator pin — guard failure mid-loop must NOT re-iterate.
# Shape: a for-loop over a GENERATOR that yields >1 items; on iteration 3 the
# yielded key is a str, which must force the type guard to side-exit mid-loop
# (boxed fallback) and the loop must continue and complete WITHOUT re-pulling
# the iterator. The generator appends every yielded item to yielded_log and
# the probe prints the log: any re-iteration would duplicate entries.
# Expected output under CPython 3.14.7 (truth table):
#   yielded: [0, 1, 2, 'str-k', 4]
#   consumed count: 5
#   duplicates: none
#   outcome: completed
#   total hit: 97

def source(yielded_log):
    for k in [0, 1, 2, "str-k", 4]:
        yielded_log.append(k)
        yield k


def main():
    yielded_log = []
    d = {0: 10, 1: 11, 2: 12, "str-k": 50, 4: 14}
    hit = 0
    outcome = "completed"
    try:
        for k in source(yielded_log):
            hit += d[k]
    except Exception as e:
        outcome = type(e).__name__ + ": " + str(e)

    print("yielded:", yielded_log)
    print("consumed count:", len(yielded_log))
    seen = {}
    for v in yielded_log:
        seen[v] = seen.get(v, 0) + 1
    dups = {v: c for v, c in seen.items() if c != 1}
    print("duplicates:", dups if dups else "none")
    print("outcome:", outcome)
    print("total hit:", hit)


main()
