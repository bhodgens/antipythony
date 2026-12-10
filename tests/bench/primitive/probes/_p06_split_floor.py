import time

S = "hello world"


def empty_split():
    return S.split()


def empty_rsplit():
    return S.rsplit()


def empty_split_sep():
    return S.split(" ")


# warm
for _ in range(1000):
    empty_split()
    empty_rsplit()
    empty_split_sep()

N = 200000
for name, fn in (("split()", empty_split), ("rsplit()", empty_rsplit), ("split(' ')", empty_split_sep)):
    best = float("inf")
    for _ in range(30):
        t0 = time.perf_counter()
        for _ in range(N):
            fn()
        best = min(best, (time.perf_counter() - t0) / N)
    print(f"{name} {best * 1e9:.1f} ns/call")
