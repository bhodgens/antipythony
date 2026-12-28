//! Issue #175 (first half): `dict.popitem` order pin + behavior pins.
//!
//! The fix removed the O(capacity) index-table scan per pop (the old shape
//! computed the key hash, DISCARDED it — `let _ = hv;` — then linearly
//! scanned `state.indices` for the slot pointing at the removed entry).
//! The tombstone now happens on the CPython recurrence chain from the
//! hash, O(1) expected, with a bounded linear fallback for the pathological
//! hash-drift case. Behavior must be IDENTICAL — only the work changes —
//! so this file pins:
//!
//!   (a) ORDER: popitem-all emits exactly CPython 3.14's LIFO sequence
//!       (reverse first-insertion order, incl. del+reinsert moving a key to
//!       the end). The expected 500-key sequence below was generated NOW
//!       from `/opt/homebrew/bin/python3.14 -S` over the deterministic key
//!       schedule `[(i*2654435761) % 1009 for i in range(500)]` (3.14 int
//!       hashes are the values themselves, so the sequence is stable across
//!       hash seeds) and is embedded as a const — no reference interpreter
//!       needed for this test. A live-CPython differential variant of the
//!       same schedule gates under the standard skip/require seam.
//!   (b) BEHAVIOR: post-pop reads (get/contains/len/items), tombstone
//!       reinsertion, the pop→shrink→re-pop boundary (resize compaction
//!       interleaved with popitem), and empty-dict exhaustion. The
//!       KeyError('popitem(): dictionary is empty') raise lives at the
//!       operation surface (ap-run methods.rs), not PyDict::popitem, which
//!       returns None — pinned here at the PyDict layer.
//!   (c) BOUNDED WORK: a true timing assertion is not possible in a unit
//!       test on shared CI hardware; the issue's gate ("popitem-all timing
//!       pin in perf corpus") keeps the perf shape honest. What IS pinned
//!       here is the algorithmic precondition the fix relies on: after a
//!       full drain, a fresh `d[k] = v` re-probe must find every slot EMPTY
//!       (no stale indices pointing at tombstoned entries), which is only
//!       guaranteed if the tombstone write actually hit the right slot on
//!       every pop. A missed tombstone (wrong slot / fallback never
//!       running) surfaces as a stale index → wrong-value reads.
//!
//! Timing note: skipped per leaf brief (CI perf lane owns the wall-clock
//! pin); no #[ignore] timing test added.

use ap_obj::dict::PyDict;
use ap_obj::int::Int;
use ap_obj::ops::repr as py_repr;
use ap_obj::value::{PyString, Value};

use std::process::Command;

mod common;

fn i(v: i64) -> Value {
    Value::Int(Int::from_i64(v))
}
fn s(v: &str) -> Value {
    Value::Str(PyString::new(v))
}

/// Deterministic key schedule (leaf brief): collisions across the small
/// 8→1024 index-table growth that this file exercises (500 keys land in a
/// 1024-slot table at load < 2/3, with mid-build resizes below).
fn schedule(n: usize) -> Vec<i64> {
    (0..n).map(|k| ((k as i64) * 2654435761) % 1009).collect()
}

/// CPython 3.14 popitem-all order over `schedule(500)`, generated live:
///   d = {k: 'v%d' % i for i, k in enumerate([(j*2654435761)%1009
///       for j in range(500)])}
///   [d.popitem()[0] for _ in range(500)]
/// (reverse of the live-entry order; del+reinsert appends, and no key in
/// the schedule repeats, so it is exactly insertion order reversed.)
const KEYS_PIN: [i64; 500] = [
    385, 455, 525, 595, 665, 735, 805, 875, 945, 6, 76, 146, 216, 286, 356, 426, 496, 566, 636,
    706, 776, 846, 916, 986, 47, 117, 187, 257, 327, 397, 467, 537, 607, 677, 747, 817, 887, 957,
    18, 88, 158, 228, 298, 368, 438, 508, 578, 648, 718, 788, 858, 928, 998, 59, 129, 199, 269,
    339, 409, 479, 549, 619, 689, 759, 829, 899, 969, 30, 100, 170, 240, 310, 380, 450, 520, 590,
    660, 730, 800, 870, 940, 1, 71, 141, 211, 281, 351, 421, 491, 561, 631, 701, 771, 841, 911,
    981, 42, 112, 182, 252, 322, 392, 462, 532, 602, 672, 742, 812, 882, 952, 13, 83, 153, 223,
    293, 363, 433, 503, 573, 643, 713, 783, 853, 923, 993, 54, 124, 194, 264, 334, 404, 474, 544,
    614, 684, 754, 824, 894, 964, 25, 95, 165, 235, 305, 375, 445, 515, 585, 655, 725, 795, 865,
    935, 1005, 66, 136, 206, 276, 346, 416, 486, 556, 626, 696, 766, 836, 906, 976, 37, 107, 177,
    247, 317, 387, 457, 527, 597, 667, 737, 807, 877, 947, 8, 78, 148, 218, 288, 358, 428, 498,
    568, 638, 708, 778, 848, 918, 988, 49, 119, 189, 259, 329, 399, 469, 539, 609, 679, 749, 819,
    889, 959, 20, 90, 160, 230, 300, 370, 440, 510, 580, 650, 720, 790, 860, 930, 1000, 61, 131,
    201, 271, 341, 411, 481, 551, 621, 691, 761, 831, 901, 971, 32, 102, 172, 242, 312, 382, 452,
    522, 592, 662, 732, 802, 872, 942, 3, 73, 143, 213, 283, 353, 423, 493, 563, 633, 703, 773,
    843, 913, 983, 44, 114, 184, 254, 324, 394, 464, 534, 604, 674, 744, 814, 884, 954, 15, 85,
    155, 225, 295, 365, 435, 505, 575, 645, 715, 785, 855, 925, 995, 56, 126, 196, 266, 336, 406,
    476, 546, 616, 686, 756, 826, 896, 966, 27, 97, 167, 237, 307, 377, 447, 517, 587, 657, 727,
    797, 867, 937, 1007, 68, 138, 208, 278, 348, 418, 488, 558, 628, 698, 768, 838, 908, 978, 39,
    109, 179, 249, 319, 389, 459, 529, 599, 669, 739, 809, 879, 949, 10, 80, 150, 220, 290, 360,
    430, 500, 570, 640, 710, 780, 850, 920, 990, 51, 121, 191, 261, 331, 401, 471, 541, 611, 681,
    751, 821, 891, 961, 22, 92, 162, 232, 302, 372, 442, 512, 582, 652, 722, 792, 862, 932, 1002,
    63, 133, 203, 273, 343, 413, 483, 553, 623, 693, 763, 833, 903, 973, 34, 104, 174, 244, 314,
    384, 454, 524, 594, 664, 734, 804, 874, 944, 5, 75, 145, 215, 285, 355, 425, 495, 565, 635,
    705, 775, 845, 915, 985, 46, 116, 186, 256, 326, 396, 466, 536, 606, 676, 746, 816, 886, 956,
    17, 87, 157, 227, 297, 367, 437, 507, 577, 647, 717, 787, 857, 927, 997, 58, 128, 198, 268,
    338, 408, 478, 548, 618, 688, 758, 828, 898, 968, 29, 99, 169, 239, 309, 379, 449, 519, 589,
    659, 729, 799, 869, 939, 0,
];

fn int_of(v: &Value) -> i64 {
    match v {
        Value::Int(Int::Smi(x)) => *x,
        other => panic!("expected Smi int, got {:?}", py_repr(other).ok()),
    }
}

fn str_of(v: &Value) -> String {
    match v {
        Value::Str(g) => g.as_str().to_string(),
        other => panic!("expected str, got {:?}", py_repr(other).ok()),
    }
}

// -- (a) ORDER pins -----------------------------------------------------------

/// Pure pinned differential: 500-key int dict drained via popitem must
/// emit exactly the CPython 3.14 LIFO sequence (embedded const above).
#[test]
fn popitem_order_matches_cpython314_pin() {
    let keys = schedule(500);
    let d = PyDict::new();
    for (pos, k) in keys.iter().enumerate() {
        d.set(i(*k), s(&format!("v{pos}"))).expect("set");
    }
    assert_eq!(d.len(), 500);
    for (pos, &want) in KEYS_PIN.iter().enumerate() {
        let (k, v) = d.popitem().expect("popitem within pinned drain");
        assert_eq!(int_of(&k), want, "popitem #{pos} key order diverged");
        // Reverse-insertion order ⇒ value at position 500-1-pos.
        assert_eq!(
            str_of(&v),
            format!("v{}", 499 - pos),
            "popitem #{pos} value"
        );
    }
    assert!(d.popitem().is_none(), "drain must exhaust exactly");
    assert_eq!(d.len(), 0);
    assert!(d.items().is_empty());
}

/// Live-CPython differential of the same drain, str-keyed variant with
/// interleaved pop/popitem churn (del+reinsert moves-to-end + mid-shrink
/// boundary in one sequence). Skips without python3.14 per the seam.
#[test]
fn popitem_churn_matches_live_cpython() {
    if common::reference_or_skip().is_none() {
        return;
    }
    common::interpreter_gate();
    common::preflight_or_panic();

    // The identical op sequence on both sides; ours prints what CPython
    // should print, and the reference is run for the same program.
    // Sequence: 40 str keys; pop k3/k7/k11; re-set k3/k7 (append); pop
    // k20/k21; then 5 popitems; then remaining keys in order via items().
    let script = "\
d={('k%d'%i):i for i in range(40)}
for j in (3,7,11): del d['k%d'%j]
d['k3']=300; d['k7']=700
del d['k20']; del d['k21']
out=[list(d.popitem()) for _ in range(5)]
out.append(list(d.keys()))
print(out)";
    let py = common::reference_or_skip().expect("reference interpreter resolved");
    let out = Command::new(py)
        .env("PYTHONHASHSEED", "0")
        .arg("-S")
        .arg("-c")
        .arg(script)
        .output()
        .expect("spawn python3.14");
    assert!(
        out.status.success(),
        "reference failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let expected = String::from_utf8_lossy(&out.stdout).trim_end().to_string();

    // Our side, same operations via the PyDict API.
    let d = PyDict::new();
    for j in 0..40i64 {
        d.set(s(&format!("k{j}")), i(j)).expect("set");
    }
    for j in [3, 7, 11] {
        assert!(d.pop(&s(&format!("k{j}"))).unwrap().is_some());
    }
    d.set(s("k3"), i(300)).expect("set k3");
    d.set(s("k7"), i(700)).expect("set k7");
    assert!(d.pop(&s("k20")).unwrap().is_some());
    assert!(d.pop(&s("k21")).unwrap().is_some());
    let mut items: Vec<(String, i64)> = Vec::new();
    for _ in 0..5 {
        let (k, v) = d.popitem().expect("churn popitem");
        items.push((str_of(&k), int_of(&v)));
    }
    let remaining: Vec<String> = d.keys().iter().map(str_of).collect();
    // Render in CPython's print(list) shape: Python repr uses SINGLE
    // quotes for these quote-free str keys; `{:?}` would emit double.
    // `out` is ONE flat list: five [key, value] pairs then the keys list.
    fn pystr(s: &str) -> String {
        format!("'{s}'")
    }
    let mut elements: Vec<String> = items
        .iter()
        .map(|(k, v)| format!("[{}, {}]", pystr(k), v))
        .collect();
    elements.push(format!(
        "[{}]",
        remaining
            .iter()
            .map(|k| pystr(k))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let ours = format!("[{}]", elements.join(", "));
    assert_eq!(
        ours, expected,
        "popitem churn sequence diverged from CPython 3.14"
    );
}

// -- (b) BEHAVIOR pins --------------------------------------------------------

/// Post-pop reads after a partial drain: the tombstoned slots must make
/// the removed keys unfindable while the survivors stay intact, and a
/// re-insert of a popped key must append (S-01-21).
#[test]
fn popitem_post_pop_reads_and_reinsert() {
    let keys = schedule(100);
    let d = PyDict::new();
    for (pos, k) in keys.iter().enumerate() {
        d.set(i(*k), s(&format!("v{pos}"))).expect("set");
    }
    let (k, _v) = d.popitem().expect("one pop");
    let popped = int_of(&k);
    assert_eq!(popped, *keys.last().unwrap(), "LIFO last-inserted");
    assert_eq!(d.len(), 99);
    assert!(!d.contains_key(&i(popped)), "popped key must be gone");
    assert!(d.get(&i(popped)).is_none());
    // Survivors intact.
    for &keep in &keys[..99] {
        assert!(d.contains_key(&i(keep)), "survivor {keep} lost");
    }
    // Reinsert appends to the end (S-01-21), then pops first again.
    d.set(i(popped), s("again")).expect("re-set");
    let (k2, v2) = d.popitem().expect("pop after reinsert");
    assert_eq!(int_of(&k2), popped);
    assert_eq!(str_of(&v2), "again");
    // items() order reflects append-on-reinsert.
    let order: Vec<i64> = d.keys().iter().map(int_of).collect();
    assert_eq!(order, keys[..99].to_vec(), "items order diverged");
}

/// Shrink-then-pop boundary: heavy `pop` pruning must trigger
/// maybe_shrink's compaction (resize purges dummies, preserves live
/// insertion order), and popitem must then keep draining correctly on
/// the REBUILT index table — the recurrence chain is re-plotted under the
/// new mask by resize_to, so the probe-based tombstone must still find
/// every slot (the fallback must never be load-bearing here).
#[test]
fn popitem_across_shrink_boundary() {
    let keys = schedule(1000);
    let d = PyDict::new();
    for (pos, k) in keys.iter().enumerate() {
        d.set(i(*k), s(&format!("v{pos}"))).expect("set");
    }
    // Prune 950 via pop() → used*8 < cap fires → compaction resize(s).
    for &k in &keys[..950] {
        assert!(d.pop(&i(k)).unwrap().is_some(), "pop {k}");
    }
    assert_eq!(d.len(), 50);
    // Drain the survivors via popitem: still exact reverse-live-order.
    let live = &keys[950..];
    for (pos, &want) in live.iter().rev().enumerate() {
        let (k, v) = d.popitem().expect("post-shrink popitem");
        assert_eq!(int_of(&k), want, "post-shrink pop #{pos}");
        assert_eq!(str_of(&v), format!("v{}", 950 + (live.len() - 1 - pos)));
    }
    assert!(d.popitem().is_none());
    // (c) precondition pin: fully drained dict re-accepts a key at a
    // clean probe — no stale index survived any tombstone write.
    for (pos, &k) in keys.iter().enumerate().take(60) {
        d.set(i(k), s(&format!("r{pos}")))
            .expect("re-set post-drain");
    }
    assert_eq!(d.len(), 60);
    for (pos, &k) in keys.iter().enumerate().take(60) {
        let v = d.get(&i(k)).expect("re-set value");
        assert_eq!(str_of(&v), format!("r{pos}"), "stale index on {k}");
    }
    // And the rebuilt dict drains LIFO again (last re-set = r59 pops first).
    for &want in keys[..60].iter().rev() {
        let (k, _) = d.popitem().expect("second drain");
        assert_eq!(int_of(&k), want);
    }
}

/// Interleaved pop()+popitem() on a small high-collision dict (keys all
/// share the modulo-1009 space and land in an 8-slot table with dummy
/// chains) — exercises the recurrence-through-DUMMY path on every pop.
#[test]
fn popitem_interleaved_with_pop_on_collision_chains() {
    // Two keys that collide in the initial 8-slot table force dummy
    // chains: hash(k)&7 equal ⇒ k ≡ mod 8. schedule gives small ints;
    // use explicit mod-8 collisions for determinism.
    let d = PyDict::new();
    let cols = [8i64, 16, 24, 32, 40, 64, 128];
    for (pos, k) in cols.iter().enumerate() {
        d.set(i(*k), i(pos as i64)).expect("set");
    }
    assert!(d.pop(&i(24)).unwrap().is_some()); // leaves DKIX_DUMMY on the chain
    let (k, v) = d.popitem().expect("interleave popitem");
    assert_eq!(int_of(&k), 128, "LIFO tail");
    assert_eq!(int_of(&v), 6);
    assert!(d.pop(&i(8)).unwrap().is_some());
    let (k, _) = d.popitem().expect("interleave popitem 2");
    assert_eq!(int_of(&k), 64);
    // 40/32/16 remain; re-adding the popped keys appends.
    d.set(i(128), i(-1)).expect("re-add tail");
    let (k, v) = d.popitem().expect("popped re-added");
    assert_eq!(int_of(&k), 128);
    assert_eq!(int_of(&v), -1);
    let rest: Vec<i64> = d.keys().iter().map(int_of).collect();
    assert_eq!(rest, vec![16, 32, 40]);
    while d.popitem().is_some() {}
    assert_eq!(d.len(), 0);
}

/// Empty-dict contract at the PyDict layer: `None` (the KeyError
/// `popitem(): dictionary is empty` is raised by the op surface in
/// ap-run/methods.rs — asserted by corpus, not reachable here without a
/// full interpreter; the None-when-empty return is the pinned seam).
#[test]
fn popitem_empty_returns_none() {
    let d = PyDict::new();
    assert!(d.popitem().is_none());
    // And after exactly draining a 1-element dict.
    d.set(s("x"), i(1)).expect("set");
    assert!(d.popitem().is_some());
    assert!(d.popitem().is_none());
    assert_eq!(d.len(), 0);
}

/// GC epoch pin (C3): every successful popitem bumps the mutation epoch
/// the ap-gc root-seed cache keys on; the None/empty call must NOT.
#[test]
fn popitem_bumps_epoch_only_on_success() {
    let d = PyDict::new();
    d.set(i(1), i(1)).expect("set");
    let before = d.mutation_epoch();
    assert!(d.popitem().is_some());
    assert!(d.mutation_epoch() > before, "epoch must advance");
    let after = d.mutation_epoch();
    assert!(d.popitem().is_none());
    assert_eq!(d.mutation_epoch(), after, "empty popitem must not bump");
}
