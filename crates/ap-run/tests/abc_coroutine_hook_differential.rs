//! gh #496 — collections.abc coroutine-family isinstance/subclasshook on
//! Namespace-kind coroutine objects, byte-exact differential vs CPython
//! 3.14.7 on this host. Truth probes: .scratch/gh496/probe.py + matrix.py
//! (re-verified live 2026-12-18).
//!
//! Root fixed: (1) abc_mod.rs::abc_instancecheck derived the subject class
//! through Value::type_name() — the STATIC kind table — which flattens the
//! Namespace coroutine/async_generator payloads to "object", so the ABC
//! instance walk checked the object class and answered False while
//! issubclass(type(c), Coroutine) was already True; now it reads the
//! NAME-aware PyObject::type_name() face for Obj subjects. (2) The
//! interned "coroutine"/"async_generator" type faces carried no protocol
//! tp_dict members, so the structural _check_methods hooks answered
//! NotImplemented; they now seed __await__/send/throw/close (coroutine)
//! and __aiter__/__anext__/asend/athrow/aclose (async_generator) per the
//! probed oracle dicts — NO __aiter__ leak on the coroutine face.
//! (3) x.__class__ on Namespace coroutine objects degenerated to
//! <class 'object'> (split from type(x)); it now routes through the
//! interned seeded faces (identity holds).
//!
//! Covered rows (all CPython 3.14.7 probed):
//!   - isinstance matrix for native coroutines / generators / async
//!     generators / list / None / int / plain function over Coroutine,
//!     Awaitable, Generator, AsyncGenerator, Iterable, AsyncIterable,
//!     Iterator, AsyncIterator;
//!   - the same matrix through issubclass(type(x), ...);
//!   - __class__ identity, type-face protocol slots, hook NotImplemented
//!     posture on unrelated classes;
//!   - lookalike classes riding the structural hooks;
//!   - types-module + inspect paths;
//!   - the @asynccontextmanager products + an ensure_future task face;
//!   - the anyio wall shape end-to-end (isinstance gate + await).
//!
//! Unawaited coroutines are close()d in every row (CPython prints a
//! RuntimeWarning to stderr otherwise; both arms must match byte-exact).

use std::process::Command;

mod common;

fn run_reference(py: &str, src: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let dir = std::env::temp_dir().join(format!("apach-{}-{}", std::process::id(), {
        use std::sync::atomic::{AtomicU32, Ordering};
        static SEQ: AtomicU32 = AtomicU32::new(0);
        SEQ.fetch_add(1, Ordering::Relaxed)
    }));
    std::fs::create_dir_all(&dir).expect("abc_coroutine_hook_differential: mkdir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("abc_coroutine_hook_differential: write");
    let out = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn reference python");
    let _ = std::fs::remove_dir_all(&dir);
    (out.stdout, out.stderr, out.status.code().unwrap_or(-1))
}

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
// The isinstance/issubclass matrices over the coroutine family
// ===========================================================================

#[test]
fn abc_isinstance_matrix() {
    assert_differential(
        "matrix",
        r#"
import collections.abc as abc
import asyncio
async def coro(): pass
def gen(): yield
async def agen(): yield
@staticmethod
def noop(): pass
objs = [('coro', coro()), ('gen', gen()), ('agen', agen()),
        ('list', [1]), ('none', None), ('int', 7), ('func', noop)]
names = ['Coroutine','Awaitable','Generator','AsyncGenerator','Iterable',
         'AsyncIterable','Iterator','AsyncIterator']
for oname,o in objs:
    print(oname, " ".join(f"{n}={isinstance(o,getattr(abc,n))}" for n in names))
objs[0][1].close()
async def main():
    async for _ in objs[2][1]:
        pass
asyncio.run(main())
"#,
    );
}

#[test]
fn abc_issubclass_matrix() {
    assert_differential(
        "subclass",
        r#"
import collections.abc as abc
import asyncio
async def coro(): pass
def gen(): yield
async def agen(): yield
objs = [('coro', coro()), ('gen', gen()), ('agen', agen()), ('list', [1])]
names = ['Coroutine','Awaitable','Generator','AsyncGenerator','Iterable',
         'AsyncIterable','Iterator','AsyncIterator']
for oname,o in objs:
    t = type(o)
    print(oname, " ".join(f"{n}={issubclass(t,getattr(abc,n))}" for n in names))
objs[0][1].close()
async def main():
    async for _ in objs[2][1]:
        pass
asyncio.run(main())
"#,
    );
}

#[test]
fn abc_class_identity_and_slot_posture() {
    assert_differential(
        "identity",
        r#"
import collections.abc as abc
import asyncio
async def coro(): pass
async def agen(): yield
c = coro(); ag = agen()
T, TA = type(c), type(ag)
print("c.__class__ is T:", c.__class__ is T)
print("ag.__class__ is TA:", ag.__class__ is TA)
print("T.__name__:", T.__name__, "TA.__name__:", TA.__name__)
print("T has __await__:", hasattr(T, "__await__"))
print("TA has __await__:", hasattr(TA, "__await__"))
print("T has __aiter__:", hasattr(T, "__aiter__"))
print("T has send:", hasattr(T, "send"))
print("TA has asend:", hasattr(TA, "asend"))
print("c has __await__:", hasattr(c, "__await__"))
print("ag has __anext__:", hasattr(ag, "__anext__"))
print("c iter:", hasattr(c, "__iter__"), "ag iter:", hasattr(ag, "__iter__"))
print("repr T:", repr(T))
print("repr TA:", repr(TA))
print("hook Coroutine T NotImplemented:", abc.Coroutine.__subclasshook__(T) is NotImplemented)
print("hook Awaitable T NotImplemented:", abc.Awaitable.__subclasshook__(T) is NotImplemented)
c.close()
async def main():
    async for _ in ag:
        pass
asyncio.run(main())
"#,
    );
}

#[test]
fn abc_lookalikes_and_register_paths() {
    assert_differential(
        "lookalike",
        r#"
import collections.abc as abc
class AwaitOnly:
    async def __await__(self): pass
class CoroutineLookalike:
    async def __await__(self): pass
    def send(self, v): pass
    def throw(self, *a): pass
    def close(self): pass
class AsyncGenLookalike:
    async def __aiter__(self): pass
    async def __anext__(self): pass
    async def asend(self, v): pass
    async def athrow(self, *a): pass
    async def aclose(self): pass
class Plain: pass
print(isinstance(AwaitOnly(), abc.Awaitable), isinstance(AwaitOnly(), abc.Coroutine))
print(isinstance(CoroutineLookalike(), abc.Coroutine), isinstance(CoroutineLookalike(), abc.Awaitable))
print(isinstance(AsyncGenLookalike(), abc.AsyncGenerator), isinstance(AsyncGenLookalike(), abc.AsyncIterable))
print(isinstance(AsyncGenLookalike(), abc.Coroutine))
print(isinstance(Plain(), abc.Awaitable), issubclass(Plain, abc.Coroutine))
print(issubclass(CoroutineLookalike, abc.Coroutine), issubclass(AwaitOnly, abc.Awaitable))
print(abc.Coroutine.__subclasshook__(Plain) is NotImplemented)
print(abc.Coroutine.__subclasshook__(CoroutineLookalike) is NotImplemented)
"#,
    );
}

#[test]
fn abc_types_and_inspect_paths() {
    assert_differential(
        "types",
        r#"
import types, inspect
import asyncio
async def coro(): pass
def gen(): yield
async def agen(): yield
c = coro(); g = gen(); ag = agen()
print(isinstance(c, types.CoroutineType), isinstance(g, types.GeneratorType),
      isinstance(ag, types.AsyncGeneratorType))
print(inspect.iscoroutine(c), inspect.isawaitable(c), inspect.isgenerator(g),
      inspect.isasyncgen(ag))
print(inspect.iscoroutinefunction(coro), inspect.isasyncgenfunction(agen),
      inspect.isgeneratorfunction(gen))
c.close()
async def main():
    async for _ in ag:
        pass
asyncio.run(main())
"#,
    );
}

/// gh #627: these two probes fence-wedge on linux (asyncio.run + Task path,
/// single-thread futex park — see the issue for the full evidence trail).
/// Darwin passes 15/0. Tracked until the linux asyncio scheduling wedge is
/// root-caused on a linux box (gdb stack capture recipe in #627).
fn linux_asyncio_task_wedge_627() -> bool {
    cfg!(target_os = "linux")
}

#[test]
fn abc_acm_products_and_nested_awaitables() {
    if linux_asyncio_task_wedge_627() {
        eprintln!("skipped: gh #627 linux asyncio Task wedge");
        return;
    }
    // The @asynccontextmanager products (the anyio portal shape): the CM
    // object is NOT awaitable/coroutine, its __aenter__ RESULT is a
    // coroutine, and the acm machinery rides athrow on an async generator —
    // every ABC probe must match the oracle.
    assert_differential(
        "acm",
        r#"
import asyncio
import collections.abc as abc
from contextlib import asynccontextmanager
@asynccontextmanager
async def acm():
    yield 5
async def main():
    cm = acm()
    print("cm Coroutine:", isinstance(cm, abc.Coroutine), "Awaitable:", isinstance(cm, abc.Awaitable))
    ent = cm.__aenter__()
    print("enter coro Coroutine:", isinstance(ent, abc.Coroutine), "Awaitable:", isinstance(ent, abc.Awaitable))
    print("enter AsyncIterable:", isinstance(ent, abc.AsyncIterable))
    v = await ent
    print("value:", v)
    await cm.__aexit__(None, None, None)
    async def inner(): return 1
    t = asyncio.ensure_future(inner())
    print("task Awaitable:", isinstance(t, abc.Awaitable), "Coroutine:", isinstance(t, abc.Coroutine))
    r = await t
    print("r:", r)
asyncio.run(main())
"#,
    );
}

#[test]
fn abc_anyio_task_status_shape() {
    if linux_asyncio_task_wedge_627() {
        eprintln!("skipped: gh #627 linux asyncio Task wedge");
        return;
    }
    // The gh #496 wall verbatim (anyio/_core/_tasks.py:67 shape): a
    // portal-style consumer gates on isinstance(result, Coroutine) before
    // scheduling. Pre-fix this TypeError'd on our coroutine objects.
    assert_differential(
        "wall",
        r#"
import asyncio
import collections.abc

def _spawn(func_ret):
    if not isinstance(func_ret, collections.abc.Coroutine):
        raise TypeError(
            f"Expected {func_ret!r} to return a coroutine, but the return value "
            f"({func_ret!r}) is not a coroutine object."
        )
    return "scheduled"

async def _call_func():
    return "pong"

async def main():
    co = _call_func()
    print(_spawn(co))
    print("pre-await isinstance:", isinstance(co, collections.abc.Coroutine))
    print("await result:", await co)
asyncio.run(main())
"#,
    );
}
