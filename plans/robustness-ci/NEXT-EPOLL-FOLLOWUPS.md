# NEXT-EPOLL-FOLLOWUPS — dispatch-ready leaf brief (scoped 2026-12-01)

Follow-up scoping for the closed epoll probe (issue #16, delivered by
`tier1-ep16` @ d56d32e, merged via 3910fd7). This brief does NOT
implement anything; it scopes the residue named in three places so a
future leaf can be dispatched verbatim:

- closed #16 closing comment, "Known limits / honest scope" list
- plans/primitive-perf/FLEET-2026-11-25-CI-FOLLOWUPS.md "NOT in scope":
  "epoll OBJECT beyond CPython-core methods (EPOLLET edge-mode tuning,
  epoll_create(sizehint) semantics beyond accepting the arg)"
- plans/antipythony/FLEET-2026-11-26-PLAN-RESIDUALS.md, parked items:
  "epoll object methods beyond the probe (fromfd/EINTR/socket-fds)"
  and "epoll fromfd/EINTR/socket-fds: follow-ups named in closed #16;
  not scheduled"

## Current state (what ep16 shipped)

`crates/ap-run/src/builtins_modules.rs`, select region, cfg-gated
`all(target_os = "linux", target_arch = "x86_64", target_env = "gnu")`:
`select.epoll` constructor, register/modify/unregister (CPython-exact
errno taxonomy), poll(timeout, maxevents) with default mask
`EPOLLIN|EPOLLPRI|EPOLLOUT`, close()/closed/fileno(), context-manager.
Gate: `select_unsupported_platform_errors_differential` byte-exact vs
CPython 3.14 (mac 48/0; x86_64-linux-gnu container 48/0).

NOT shipped (the residue this brief scopes):
1. `epoll.fromfd`
2. `sizehint`/`flags` constructor-arg validation error texts
3. EINTR retries that run Python signal handlers
4. EPOLLET edge-triggered semantics beyond exporting the constant
5. socket-fd paths (register on a socket fd)
6. `type(ep)` / `isinstance(ep, select.epoll)` identity (object is an
   `Opaque` with bound-method markers)

## Priority ordering + effort class

| item | why | class |
|---|---|---|
| 2. sizehint/flags error texts | cheapest real-conformance win: `epoll(n)` and `epoll(flags=...)` wrong-type/wrong-value errors; CPython validates sizehint range (SIZE_MAX limit) and flags type | SMALL |
| 1. fromfd | single syscall wrapper (epoll_create1-like on an existing fd), mirrors the existing constructor plumbing | SMALL |
| 5. socket-fd register paths | scrapy/twisted currently route through poll(2); this unblocks EpollSelector (`selectors.DefaultSelector` class-name probe) — completeness, not a live blocker per #16's own "not yet proven affected" | MEDIUM |
| 4. EPOLLET edge-mode | behavior surface only (constant already exported); needs a differential probe pair to pin CPython's edge-vs-level round-trip semantics | MEDIUM |
| 3. EINTR + signal handlers | EINTR-from-epoll_wait → Python-handler wakeups; couples to the interpreter signal machinery, biggest blast radius | LARGE (gate behind its own design note) |
| 6. type identity | NOT an epoll item — it is the shared Opaque-type-identity posture (token-repr family, see NEXT-PYDIFF divergences). Do not fix inside an epoll leaf. | FILED ELSEWHERE |

Recommended dispatch: ONE leaf covering items 2+1 (+ optionally 4's
probe-only scoping), items 5 and 3 as separate leaves if ever proven
affected. Do NOT bundle 3 with anything else.

## Exact probe / gate / honest-stop structure

### Probes (extend `select_unsupported_platform_errors_differential`
in `crates/ap-run/tests/stdlib_modules_differential.rs` — additions
only, never weaken existing rows; byte-exact vs live CPython 3.14 in
the x86_64-linux-gnu container, mac run stays green + cfg-skipped):

- P1 (sizehint): `select.epoll(-1)` and `select.epoll(2**64)` raise
  exactly CPython's error text/rc; `select.epoll(0)` succeeds
  (CPython accepts sizehint and ignores it on epoll_create1 paths —
  pin whatever the container oracle does, do not guess). Wrong-type
  `select.epoll("x")` → TypeError text byte-exact.
- P2 (flags): `select.epoll(1, flags=0)`-shaped wrong-flag values
  raise CPython's exact error; valid `EPOLL_CLOEXEC` round-trips.
- P3 (fromfd): `fd = epoll().fileno()`; `ep2 = select.fromfd(fd)`;
  `ep2.register(pipe_w, EPOLLIN)`; write to pipe; `ep2.poll()` returns
  `[(fd, EPOLLIN)]`; closed source object and ep2 are independent
  (pin CPython's actual dup/non-dup behavior — probe first, then pin).
- P4 (EPOLLET, probe-only if not implementing): register a pipe with
  `EPOLLIN|EPOLLET`, write once, poll twice — first poll returns the
  event, second returns [] (edge vs level discriminator). Record
  CPython's bytes verbatim as the gate spec whether or not the leaf
  implements EPOLLET.

### Gates (all first-hand, in the leaf's own CARGO_TARGET_DIR):

- `cargo test -p ap-run select` — full select family green on macOS
  (cfg-skipped rows stay skipped) AND in the x86_64-linux-gnu
  container against uv CPython 3.14 oracle: 48+passed / 0 failed
  baseline grown by the new probe rows only.
- Byte-exactness: every new differential row compares stdout bytes,
  rc, and stderr against the live container CPython — same standard
  ep16 used (`/tmp/ep16_linux_gate.log` shape: `48 passed; 0 failed`).
- `cargo build --release -p ap-cli` in the container still links the
  cfg-gated region cleanly (the gate is linux+gnu only).
- ONE heavy cargo lane; CARGO_BUILD_JOBS=4 (machine load policy,
  docs/test-interpreter-lock-policy.md).

### Honest-stop rules (binding):

- macOS is unaffected BY CONSTRUCTION: every new row is inside the
  same cfg gate; the mac gate suite must show the same skip pattern
  as today. A mac-side failure means the gate leaked — stop and fix
  the cfg, do not weaken probes.
- If the container CPython oracle is unavailable, STOP: probe rows
  must not be pinned from memory or docs. Record "probe deferred,
  row added as #[ignore] with the reason" instead of guessing bytes.
- If P3 (fromfd) reveals fd ownership semantics that differ from the
  constructor path (dup vs borrowed), implement whichever CPython
  does; if undecidable from probes, ship the constructor-shaped
  behavior and record the divergence in this file's Postmortem
  section rather than in a code comment.
- Do NOT touch item 6 (type identity) — different family, different
  leaf. Do NOT widen the cfg gate beyond linux-gnu-x86_64.
- Corpus only grows: existing select differential rows are immutable;
  new rows are additive.

## Ownership boundaries (if dispatched per the fleet pattern)

- select region of `crates/ap-run/src/builtins_modules.rs` + select
  probe rows in `crates/ap-run/tests/stdlib_modules_differential.rs`
  — EXCLUSIVE to this leaf.
- No shared-file touches; no push/merge (orchestrator owns trunk);
  own branch/worktree naming `tier1-epoll-fu` + `~/.git/worktrees/
  leaf-epoll-fu`; fmt own crate only; zero NEW unsafe
  (`scripts/unsafe_report.sh --diff` unchanged).

## Postmortem

(filled by the dispatched leaf: probes added, gates measured, any
divergence records, gate logs path)
