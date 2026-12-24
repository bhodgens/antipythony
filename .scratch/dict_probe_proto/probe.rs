// Prototype: inline probe vs helper-call+try_lock floor for a smi-keyed dict
// access. Measures the D2 question the design docs leave open: how much does
// the inline descriptor probe save over a seam-call-shaped access on this
// hardware (Apple M2 Ultra)?
//
// NOT production code. Sits in .scratch/ per the investigation brief.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

const N: usize = 32768;

// ---- Shape A: today's AOT path. One helper-shaped call + Mutex try_lock +
// ---- Vec<Option<Entry>> two-level probe (dict.rs get_i64_raw_unboxed shape).
struct Entry {
    key: i64,
    val: i64,
}
struct DictA {
    state: Mutex<DictStateA>,
}
struct DictStateA {
    indices: Vec<isize>,
    entries: Vec<Option<Entry>>,
    mask: usize,
}

impl DictA {
    fn new(keys: &[i64]) -> Self {
        let n = keys.len().next_power_of_two() * 2;
        let mut indices = vec![-1isize; n];
        let mut entries: Vec<Option<Entry>> = Vec::with_capacity(keys.len());
        let mask = n - 1;
        for &k in keys {
            let h = hash_i64(k) as usize;
            let mut i = h & mask;
            let mut perturb = h;
            loop {
                if indices[i] == -1 {
                    indices[i] = entries.len() as isize;
                    entries.push(Some(Entry { key: k, val: k }));
                    break;
                }
                perturb >>= 5;
                i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & mask;
            }
        }
        DictA {
            state: Mutex::new(DictStateA {
                indices,
                entries,
                mask,
            }),
        }
    }

    // The helper-call-shaped access: out-of-line function the "emitted code"
    // calls, taking the try_lock, exactly like get_i64_raw_unboxed via the
    // apjit_h_subscript_aot seam (one call, one lock, the probe).
    #[inline(never)]
    fn aot_seam_get(&self, key: i64, out: &mut i64) -> bool {
        let state = match self.state.try_lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        let h = hash_i64(key) as usize;
        let mut i = h & state.mask;
        let mut perturb = h;
        loop {
            match state.indices[i] {
                -1 => return false,
                ix => {
                    let e = state
                        .entries
                        .get(ix as usize)
                        .and_then(|e| e.as_ref())
                        .unwrap();
                    if e.key == key {
                        *out = e.val;
                        return true;
                    }
                }
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }
}

// ---- Shape B: the D2 published-descriptor inline probe. Descriptor fields
// ---- loaded once per access, then an inlined bounded probe with NO call and
// ---- NO lock (epoch gate elided for the single-thread steady state; the D2
// ---- enter/exit pair is the delta we also measure as Shape C).
struct SmiDesc {
    mask: u64,
    slots: *const i32,
    keys: *const i64,
    vals: *const i64,
    epoch: AtomicU64,
}
struct DictB {
    desc: SmiDesc,
    _slots: Vec<i32>,
    _keys: Vec<i64>,
    _vals: Vec<i64>,
}

impl DictB {
    fn new(keys: &[i64]) -> Self {
        let n = keys.len().next_power_of_two() * 2;
        let mask = (n - 1) as u64;
        let mut slots = vec![-1i32; n];
        let mut kv: Vec<(i64, i64)> = keys.iter().map(|&k| (k, k)).collect();
        for (si, &(k, _)) in kv.iter().enumerate() {
            let h = hash_i64(k) as u64 as usize;
            let mut i = h & (n - 1);
            let mut perturb = h;
            loop {
                if slots[i] == -1 {
                    slots[i] = si as i32;
                    break;
                }
                perturb >>= 5;
                i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & (n - 1);
            }
        }
        let ksv: Vec<i64> = kv.iter().map(|e| e.0).collect();
        let vsv: Vec<i64> = kv.iter().map(|e| e.1).collect();
        let mut d = DictB {
            desc: SmiDesc {
                mask,
                slots: std::ptr::null(),
                keys: std::ptr::null(),
                vals: std::ptr::null(),
                epoch: AtomicU64::new(0),
            },
            _slots: slots,
            _keys: ksv,
            _vals: vsv,
        };
        d.desc.slots = d._slots.as_ptr();
        d.desc.keys = d._keys.as_ptr();
        d.desc.vals = d._vals.as_ptr();
        d
    }

    // The inline probe: exactly the CLIF shape D2 §5 emits (mask/slots/keys/
    // vals loads + bounded recurrence). As a Rust fn it inlines to roughly the
    // same instruction stream the emitted CLIF would produce.
    #[inline(always)]
    fn inline_probe(&self, key: i64) -> Option<i64> {
        let mask = self.desc.mask;
        let slots = self.desc.slots;
        let keys = self.desc.keys;
        let vals = self.desc.vals;
        let h = hash_i64(key) as u64 as usize;
        let mut i = h & mask as usize;
        let mut perturb = h;
        let mut n = 0u32;
        loop {
            let s = unsafe { *slots.add(i) };
            if s == -1 {
                return None;
            }
            if s >= 0 {
                let k = unsafe { *keys.add(s as usize) };
                if k == key {
                    return Some(unsafe { *vals.add(s as usize) });
                }
            }
            n += 1;
            if n >= 8 {
                return None;
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & mask as usize;
        }
    }

    // Shape C: the D2 enter/exit protocol — one call to a gate-taking helper
    // on each side of the inline probe (the reader-gate pair §4 specifies;
    // modeled as two #[inline(never)] calls + epoch check).
    #[inline(never)]
    fn enter(&self) -> (&SmiDesc, u64) {
        (&self.desc, self.desc.epoch.load(Ordering::Acquire))
    }
    #[inline(never)]
    fn exit(&self, e: u64, hit: bool) -> bool {
        hit && self.desc.epoch.load(Ordering::Acquire) == e
    }
}

// CPython's hash for smis: identity + the -1 -> -2 remap. For our keys
// (positive, < 2^62) it is the identity — same in both shapes.
#[inline(always)]
fn hash_i64(x: i64) -> i64 {
    const P: i64 = 0x1fff_ffff_ffff_ffff;
    if x > -P && x < P {
        return if x == -1 { -2 } else { x };
    }
    let m = (x.unsigned_abs() % (P as u64)) as i64;
    if m == -1 {
        -2
    } else {
        m
    }
}

fn bench(name: &str, mut f: impl FnMut()) {
    f();
    let mut best = f64::INFINITY;
    for _ in 0..9 {
        let t = Instant::now();
        f();
        let el = t.elapsed().as_secs_f64() * 1e9 / N as f64;
        best = best.min(el);
    }
    println!("{name}: {best:.1} ns/op");
}

fn main() {
    let keys: Vec<i64> = (0..N)
        .map(|i| (i as i64).wrapping_mul(2654435761) & ((1i64 << 62) - 1))
        .collect();
    let da = DictA::new(&keys);
    let db = DictB::new(&keys);

    // Sanity: same answers.
    for &k in &keys {
        let mut o = 0i64;
        assert!(da.aot_seam_get(k, &mut o) && o == k);
        assert_eq!(db.inline_probe(k), Some(k));
    }

    bench("A_seam_call_trylock", || {
        let mut s = 0i64;
        let mut o = 0i64;
        for &k in &keys {
            if da.aot_seam_get(k, &mut o) {
                s += o;
            }
        }
        std::hint::black_box(s);
    });

    bench("B_inline_probe", || {
        let mut s = 0i64;
        for &k in &keys {
            if let Some(v) = db.inline_probe(k) {
                s += v;
            }
        }
        std::hint::black_box(s);
    });

    bench("C_enter_probe_exit", || {
        let mut s = 0i64;
        for &k in &keys {
            let (desc, e) = db.enter();
            let hit = {
                let mask = desc.mask;
                let slots = desc.slots;
                let dkeys = desc.keys;
                let vals = desc.vals;
                let h = hash_i64(k) as u64 as usize;
                let mut i = h & mask as usize;
                let mut perturb = h;
                let mut n = 0u32;
                let mut r = None;
                loop {
                    let sidx = unsafe { *slots.add(i) };
                    if sidx == -1 {
                        break;
                    }
                    if sidx >= 0 {
                        let kk = unsafe { *dkeys.add(sidx as usize) };
                        if kk == k {
                            r = Some(unsafe { *vals.add(sidx as usize) });
                            break;
                        }
                    }
                    n += 1;
                    if n >= 8 {
                        break;
                    }
                    perturb >>= 5;
                    i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & mask as usize;
                }
                r
            };
            if db.exit(e, hit.is_some()) {
                s += hit.unwrap();
            }
        }
        std::hint::black_box(s);
    });
}
