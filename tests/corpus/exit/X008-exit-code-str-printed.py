# T-18 exit corpus X008
# Cites: C-29, C-01
# Pins: a str exit code prints str(code)+newline to STDERR and exits 1
# (CPython handle_system_exit non-int branch).
raise SystemExit('bye')
