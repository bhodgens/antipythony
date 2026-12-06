# T-18 exit corpus X001
# Cites: C-29, C-01
# Pins: uncaught SystemExit with an int code beyond C long (> 2^63) — CPython
# maps it to status 255 SILENTLY (PyLong_AsLong overflow path in
# handle_system_exit); no OverflowError noise on stderr (gh #195).
raise SystemExit(2**70)
