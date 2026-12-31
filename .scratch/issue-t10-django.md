# T10 Django: full-stack band (new stretch tier, owner ruling 2026-12-21 - LAST in ladder)

Parent: #20. New stretch-ladder target, deliberately LAST: Django has the
widest stdlib band of any target (sqlite3, logging, email.mime,
http.cookies, datetime, decimal, re, hashlib, functools, threading,
unittest machinery, template engine compiling to Python code) and
depends on the ecosystem tiers below it being solid.

Position in ladder: after T6 pip, T7 rich, T8 httpx, T9 PyNum; rides on
T4 fastapi's live-server leg (gh #599) for the HTTP band and the T5
reopened chain (gh #600) only if a C-extension depth is reached (it
should not be - Django core is pure-Python).

## Gate definition (GREEN)

GREEN = a minimal pinned Django project (one app, 2-3 models, one
admin-registered model, fixed fixtures) completes under antipythony with
verdict-identical behavior vs CPython 3.14, gated in CI:

1. `manage.py check` + `manage.py migrate` against a temp sqlite file:
   identical exit code, applied-migration list, and schema hash.
2. Fixed-fixture ORM round-trip: insert/queryset/filter/aggregate via a
   script, output byte-identical (pinned queryset reprs).
3. `manage.py test` on a fixed small test module: verdict-identical
   (same pass/fail/skip counts, byte-identical output).
4. Template engine: render fixed templates (inheritance, filters,
   tags) byte-identical. This exercises Django's template-to-bytecode
   compile+exec path.
5. Port to `tests/` as a pytest differential suite wired into CI
   (nightly cadence acceptable; per-merge for `manage.py check`).

## Known walls to survey first

- sqlite3 module surface depth (the db backend - biggest single band)
- django.utils.functional lazy/proxy machinery (copy, pickle, hash)
- ModelBase metaclass + contrib app loading order
- email.mime construction (system email checks)
- gh #569 sweep3 families (collections/typing/enum faces Django leans on)
- unittest differential posture (collection hang documented pre-existing
  in HANDOFF-2026-12-19 - must be resolved or scoped around)

## Exit criterion

pytest differential suite green in CI on two consecutive main runs
(check/migrate/template legs) + three consecutive nightly greens (ORM/
manage.py test legs).
