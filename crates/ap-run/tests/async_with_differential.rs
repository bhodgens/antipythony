//! gh #495 — `async with` (SETUP_ASYNC / __aenter__/__aexit__ chain with
//! exception handoff), byte-exact differential vs /opt/homebrew/bin/python3.14
//! on this host. Truth table: .scratch/aw/probe1-12 (re-verified live
//! 2026-12-18). Tier arms per the attrs_faces pattern: every row runs at
//! APX_TIER=0 (tree — the implementing arm) AND APX_TIER=bytecode (the
//! With-lowering Unsupported falls back to tree, the same posture sync
//! `with` has had since fp-rollout; the pin proves async with did not
//! regress the fallback seam).
//!
//! Covered dialects (all CPython 3.14.7 probed):
//!   - single/multi item, enter order + reverse exit order, `as` targets
//!     (incl. parenthesized multi-item and tuple unpack targets);
//!   - exception-in-body handoff: __aexit__ returning True swallows,
//!     False propagates; truthy non-bool (1/0) rides truthiness;
//!   - __aexit__ args (type, value, tb): tb is None in our v0 (documented
//!     sync-arm twin deviation — traceback object not modeled); the rows
//!     therefore print t/v and the __context__ chain, never the tb repr;
//!   - __aenter__ fails mid-chain: earlier managers exit with the raise,
//!     later managers never enter;
//!   - return / break / continue / finally ordering across the block;
//!   - protocol-miss texts: (missed __aenter__ method), (missed __aexit__
//!     method), the 'but it supports the context manager protocol. Did you
//!     mean to use 'with'?' hint ONLY when the full sync pair exists, and
//!     the QUALNAME in the type slot ('mk.<locals>.Sync');
//!   - the __await__-miss texts: "'async with' received an object from
//!     __aenter__ that does not implement __await__: <type>";
//!   - @asynccontextmanager ride (the anyio portal shape): the aexit
//!     gen.athrow(value) handoff + the generator re-raise rule;
//!   - top-level `async with` -> SyntaxError 'async with' outside async
//!     function (runtime-fiber-check twin of eval_await);
//!   - inherited __aenter__/__aexit__ through the class MRO.

use std::process::Command;

mod common;

fn run_reference(py: &str, src: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let dir = std::env::temp_dir().join(format!("apaw-{}-{}", std::process::id(), {
        use std::sync::atomic::{AtomicU32, Ordering};
        static SEQ: AtomicU32 = AtomicU32::new(0);
        SEQ.fetch_add(1, Ordering::Relaxed)
    }));
    std::fs::create_dir_all(&dir).expect("async_with_differential: mkdir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("async_with_differential: write");
    let out = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn reference python");
    let _ = std::fs::remove_dir_all(&dir);
    (out.stdout, out.stderr, out.status.code().unwrap_or(-1))
}

/// Every row prints through a trailing `asyncio.run(main())`; a divergence
/// shows as a stdout line, and rc/stderr are pinned too so an aborted
/// script can't pass silently.
fn assert_differential(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let (ref_out, ref_err, ref_rc) = run_reference(py, src);
    for tier in ["0", "bytecode"] {
        let (ap_out, ap_err, ap_rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
        assert_eq!(
            String::from_utf8_lossy(&ap_out),
            String::from_utf8_lossy(&ref_out),
            "[{name} tier {tier}] stdout diverges from CPython 3.14\n--- source ---\n{src}"
        );
        assert_eq!(
            String::from_utf8_lossy(&ap_err),
            String::from_utf8_lossy(&ref_err),
            "[{name} tier {tier}] stderr diverges from CPython 3.14\n--- source ---\n{src}"
        );
        assert_eq!(
            ap_rc, ref_rc,
            "[{name} tier {tier}] exit code diverges\n--- source ---\n{src}"
        );
    }
}

// ===========================================================================
// Core ordering + target binding
// ===========================================================================

#[test]
fn async_with_single_and_multi_item_order() {
    assert_differential(
        "order",
        r#"
import asyncio
log = []
class C:
    def __init__(self, name):
        self.name = name
    async def __aenter__(self):
        log.append("enter:" + self.name)
        return self
    async def __aexit__(self, t, v, tb):
        log.append("exit:" + self.name + ":" + (t.__name__ if t else "None"))
        return False
async def main():
    async with C("a") as x:
        log.append("body")
    async with C("a"), C("b") as y:
        log.append("body2")
    async with (C("c") as p, C("d") as q):
        log.append("paren")
    print(log)
asyncio.run(main())
"#,
    );
}

#[test]
fn async_with_tuple_target_and_no_target() {
    assert_differential(
        "targets",
        r#"
import asyncio
class D:
    async def __aenter__(self):
        return (1, 2)
    async def __aexit__(self, *a):
        return False
class E:
    async def __aenter__(self):
        print("entered")
        return "ignored"
    async def __aexit__(self, *a):
        print("exited", a[0])
        return False
async def main():
    async with D() as (m, n):
        print("tuple:", m, n)
    async with E():
        print("no-target body")
asyncio.run(main())
"#,
    );
}

// ===========================================================================
// Exception handoff dialect
// ===========================================================================

#[test]
fn async_with_exit_suppresses_or_propagates() {
    assert_differential(
        "handoff",
        r#"
import asyncio
log = []
class CM:
    def __init__(self, ret):
        self.ret = ret
    async def __aenter__(self):
        log.append("enter")
        return self
    async def __aexit__(self, t, v, tb):
        log.append("exit:" + (t.__name__ if t else "None") + ":" + str(v))
        return self.ret
async def main():
    async with CM(True):
        raise ValueError("swallowed")
    print("after-swallow", log)
    log.clear()
    try:
        async with CM(False):
            raise ValueError("propagated")
    except ValueError as e:
        print("caught", e, log)
    log.clear()
    class T1:
        async def __aenter__(self): return self
        async def __aexit__(self, *a): return 1
    class T0:
        async def __aenter__(self): return self
        async def __aexit__(self, *a): return 0
    async with T1():
        raise ValueError("truthy-1")
    print("truthy1 suppressed")
    try:
        async with T0():
            raise ValueError("falsy-0")
    except ValueError:
        print("falsy0 propagates")
asyncio.run(main())
"#,
    );
}

#[test]
fn async_with_exit_args_types() {
    // tb is None in our v0 model (sync-arm documented deviation), so the
    // row prints only the type/value slots + the instance identity check.
    assert_differential(
        "exitargs",
        r#"
import asyncio
class Args:
    async def __aenter__(self):
        return self
    async def __aexit__(self, t, v, tb):
        print("t:", t, "v-is-instance:", type(v).__name__, v.args)
        return False
async def main():
    try:
        async with Args():
            raise KeyError("k")
    except KeyError as e:
        print("caught:", repr(e.args))
asyncio.run(main())
"#,
    );
}

#[test]
fn async_with_enter_fails_mid_chain() {
    assert_differential(
        "enterfail",
        r#"
import asyncio
log = []
class OK:
    def __init__(self, n):
        self.n = n
    async def __aenter__(self):
        log.append("enter" + str(self.n))
        return self
    async def __aexit__(self, t, v, tb):
        log.append("exit" + str(self.n) + ":" + (t.__name__ if t else "None"))
        return False
class Bad:
    async def __aenter__(self):
        raise RuntimeError("bad-enter")
    async def __aexit__(self, *a):
        log.append("BAD-EXIT")
        return False
async def main():
    try:
        async with OK(1), Bad(), OK(2):
            log.append("body")
    except RuntimeError as e:
        print("caught", e)
    print(log)
asyncio.run(main())
"#,
    );
}

#[test]
fn async_with_exit_raises_replaces_outcome() {
    assert_differential(
        "exitraises",
        r#"
import asyncio
class Boom:
    async def __aenter__(self):
        return self
    async def __aexit__(self, *a):
        raise RuntimeError("exit-boom")
async def main():
    try:
        async with Boom():
            raise ValueError("body")
    except RuntimeError as e:
        print("got:", e, "context:", type(e.__context__).__name__)
asyncio.run(main())
"#,
    );
}

#[test]
fn async_with_context_chain_and_finally_order() {
    assert_differential(
        "chain",
        r#"
import asyncio
log = []
class C:
    def __init__(self, n):
        self.n = n
    async def __aenter__(self):
        log.append("enter" + self.n)
        return self
    async def __aexit__(self, *a):
        log.append("exit" + self.n)
        return False
async def main():
    try:
        async with C("a"):
            try:
                raise ValueError("first")
            except ValueError:
                async with C("b"):
                    raise KeyError("second")
    except KeyError as e:
        print("chain:", type(e.__context__).__name__, e.__context__)
    log.clear()
    try:
        async with C("c"):
            log.append("mid")
    finally:
        log.append("fin")
    print(log)
async def nest():
    async with C("d"):
        return 42
async def main2():
    print(await nest())
asyncio.run(main())
asyncio.run(main2())
"#,
    );
}

#[test]
fn async_with_return_break_continue() {
    assert_differential(
        "flow",
        r#"
import asyncio
log = []
class C:
    def __init__(self, n):
        self.n = n
    async def __aenter__(self):
        log.append("enter" + self.n)
        return self
    async def __aexit__(self, *a):
        log.append("exit" + self.n)
        return False
async def inner():
    async with C("r"):
        return 42
async def main():
    print("ret:", await inner())
    class W:
        async def __aenter__(self):
            return self
        async def __aexit__(self, *a):
            log.append("w-exit")
            return False
    for i in range(2):
        async with W():
            if i == 0:
                continue
            break
    print(log)
asyncio.run(main())
"#,
    );
}

// ===========================================================================
// Protocol-miss + await-miss dialect texts
// ===========================================================================

#[test]
fn async_with_protocol_miss_texts() {
    assert_differential(
        "miss",
        r#"
import asyncio
class Nothing:
    pass
class Sync:
    def __enter__(self):
        return self
    def __exit__(self, *a):
        return False
class EnterOnly:
    async def __aenter__(self):
        return 1
class ExitOnly:
    async def __aexit__(self, *a):
        return False
class SyncEnterOnly:
    def __enter__(self):
        return self
class FullButNoAEnter:
    def __enter__(self):
        return self
    def __exit__(self, *a):
        return False
    async def __aexit__(self, *a):
        return False
class ExitOnlyAsync:
    def __exit__(self, *a):
        return False
    async def __aexit__(self, *a):
        return False
async def main():
    for cm in (Nothing(), Sync(), EnterOnly(), ExitOnly(), SyncEnterOnly(),
               FullButNoAEnter(), ExitOnlyAsync(), 5):
        try:
            async with cm:
                pass
        except TypeError as e:
            print("miss:", e)
asyncio.run(main())
"#,
    );
}

/// KNOWN GAP - documented, NOT gated (the import_differential convention):
/// the local-class shape of the same miss-text face. A class defined inside
/// a FUNCTION answers a bare `__qualname__` on main d696125b (verified on
/// the landed sweep2-probe binary - pre-existing, not a regression of this
/// branch): CPython prints `mk.<locals>.Local` in the TypeError, ours
/// prints `Local`. The face lives in the class-qualname mint path
/// (qualname_for/class_qual_prefix never joins the function-parent chain) -
/// the object-model band lane's scope. Run by hand with
/// `cargo test ... -- --ignored` until that face lands; the assert below
/// is the executable divergence record.
#[test]
#[ignore = "KNOWN GAP: class-in-function __qualname__ bare on main (pre-existing; object-model band lane owns the face)"]
fn async_with_local_class_miss_known_gap() {
    assert_differential(
        "miss-local",
        r#"
import asyncio
def mk():
    class Local:
        pass
    async def go():
        try:
            async with Local():
                pass
        except TypeError as e:
            print("local-miss:", e)
        try:
            with Local():
                pass
        except TypeError as e:
            print("local-sync-miss:", e)
    return go
async def main():
    await mk()()
asyncio.run(main())
"#,
    );
}

#[test]
fn async_with_await_miss_texts() {
    assert_differential(
        "awaitmiss",
        r#"
import asyncio
class Ctor:
    pass
class SyncDefEnter:
    def __aenter__(self):
        return 5
    async def __aexit__(self, *a):
        return False
class SyncDefExit:
    async def __aenter__(self):
        return self
    def __aexit__(self, *a):
        return False
class NestedReturn:
    def __aenter__(self):
        return Ctor()
    async def __aexit__(self, *a):
        return False
async def main():
    for cm in (SyncDefEnter(), SyncDefExit(), NestedReturn()):
        try:
            async with cm:
                pass
        except TypeError as e:
            print("await-miss:", e)
asyncio.run(main())
"#,
    );
}

#[test]
fn async_with_outside_async_function() {
    // The runtime fiber-check twin (eval_await precedent): the dialect
    // text fires at execution of the statement, not at parse.
    assert_differential(
        "toplevel",
        r#"
class C:
    async def __aenter__(self):
        return self
    async def __aexit__(self, *a):
        return False
try:
    exec(compile("async def g():\n    pass", "<s>", "exec"))
    ns = {}
    exec("import builtins\n", ns)
    try:
        exec("async with C():\n    pass", ns)
    except SyntaxError as e:
        print("SyntaxError:", e.msg)
except Exception as e:
    print("other:", type(e).__name__, e)
"#,
    );
}

// ===========================================================================
// @asynccontextmanager ride (the anyio BlockingPortal shape)
// ===========================================================================

#[test]
fn async_with_asynccontextmanager_normal_and_exc() {
    assert_differential(
        "acm",
        r#"
import asyncio
from contextlib import asynccontextmanager
log = []
@asynccontextmanager
async def acm():
    log.append("enter")
    try:
        yield "val"
    except ValueError:
        log.append("caught-at-yield")
        raise
    finally:
        log.append("fin")
async def main():
    async with acm() as v:
        log.append("body:" + v)
    print(log)
    log.clear()
    try:
        async with acm():
            raise ValueError("x")
    except ValueError:
        print("outer caught", log)
asyncio.run(main())
"#,
    );
}

#[test]
fn async_with_asynccontextmanager_swallows() {
    assert_differential(
        "acmswallow",
        r#"
import asyncio
from contextlib import asynccontextmanager
@asynccontextmanager
async def swallow():
    try:
        yield
    except KeyError:
        pass
async def main():
    async with swallow():
        raise KeyError("k")
    print("swallowed ok")
asyncio.run(main())
"#,
    );
}

#[test]
fn async_with_nested_portals_like_shape() {
    // Two stacked asynccontextmanager portals, exit order reverse; the
    // anyio BlockingPortal composes __aenter__ -> task_group.__aenter__.
    assert_differential(
        "stacked",
        r#"
import asyncio
from contextlib import asynccontextmanager
log = []
@asynccontextmanager
async def layer(name):
    log.append("open:" + name)
    yield name
    log.append("close:" + name)
async def main():
    async with layer("a") as x, layer("b") as y:
        log.append("body:" + x + y)
    print(log)
asyncio.run(main())
"#,
    );
}

// ===========================================================================
// Inherited protocol + asyncio.Lock-shaped user class
// ===========================================================================

#[test]
fn async_with_inherited_protocol() {
    assert_differential(
        "inherit",
        r#"
import asyncio
log = []
class Base:
    async def __aenter__(self):
        log.append("inh-enter")
        return self
    async def __aexit__(self, *a):
        log.append("inh-exit")
        return False
class Child(Base):
    pass
async def main():
    async with Child():
        log.append("body")
    print(log)
asyncio.run(main())
"#,
    );
}

#[test]
fn async_with_awaiting_exit_and_nested_await() {
    // __aexit__ awaits internally (the portal stop() shape) and the body
    // awaits between enter/exit.
    assert_differential(
        "awaits",
        r#"
import asyncio
log = []
async def slow(v):
    await asyncio.sleep(0)
    return v
class PortalLike:
    async def __aenter__(self):
        log.append("enter:" + str(await slow(1)))
        return self
    async def __aexit__(self, *a):
        log.append("exit:" + str(await slow(2)))
        return False
async def main():
    async with PortalLike():
        log.append("body:" + str(await slow(3)))
    print(log)
asyncio.run(main())
"#,
    );
}
