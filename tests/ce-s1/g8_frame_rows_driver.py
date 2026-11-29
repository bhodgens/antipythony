# G8 driver — the frame-row buffer is UNINITIALISED spare capacity; the
# runtime must WRITE rows into it, never assign over (and drop) garbage slots.
#
# RED (pre-fix): rc 134 with
#     malloc: pointer being freed was not allocated ... (abort)
# GREEN (post-fix): prints `rows -> n1=<count> n2=<count>` with count > 0
# and exits 0. Run it five times (the shell loop below) — the abort is
# deterministic, not probabilistic:
#     for i in 1 2 3 4 5; do antipythony run g8_frame_rows_driver.py || echo rc=$?; done
import g8_frame_rows


def depth(n):
    if n == 0:
        return g8_frame_rows.rows()
    return depth(n - 1)


n = depth(3)
print("G8 rows=%d survived=%s" % (n, n > 0), flush=True)
