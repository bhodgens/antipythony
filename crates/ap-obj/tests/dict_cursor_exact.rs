//! D1 (P09-DICT-CORE-PRICING): epoch-validated dict.iter cursor pins.
//!
//! Pins the `PyDict::dict_cursor` / `PyDict::next_key` pull API against the
//! CPython 3.14.7 `dictiter_iternext` boundary semantics, PROBED LIVE on
//! this host (python3.14 via /opt/homebrew, 2026-12-05; the EXPECTED bytes
//! below are the recorded truth table):
//!
//!   * set() on an EXISTING key mid-iteration is NOT an error (CPython
//!     compares di_used vs ma_used; an overwrite leaves ma_used alone).
//!     Our epoch BUMPS on overwrite, so the validation is epoch-primary +
//!     size-validated: epoch moved + count unchanged => re-stamp, continue.
//!   * insert-new-key / del / popitem / clear mid-iteration =>
//!     RuntimeError('dictionary changed size during iteration') at the
//!     NEXT pull (never yielding past the mutation), STICKY: later pulls
//!     keep rejecting even if the size is restored (CPython di_used = -1).
//!   * pop() of an ABSENT key mutates nothing and raises nothing.
//!   * a CLEAN exhaustion DISARMS the cursor (CPython di->di_dict = NULL):
//!     later pulls answer Ok(None) even after real mutations.
//!   * del + re-insert (net count unchanged) resumes: the re-appended
//!     entry yields at the END (entries is append-only between resizes).
//!   * mutation BETWEEN iter() and the first pull rejects at pull 0.
//!   * an EMPTY dict iterates to immediate clean exhaustion.
//!   * re-iteration pulls a FRESH cursor (each iter() call stamps anew).
//!
//! Order discipline: the cursor validates under the dict state guard with
//! the Stage C Acquire getter / Release bump pair (probe-cache precedent);
//! see the D1 block in crates/ap-obj/src/dict.rs.

use ap_obj::dict::{DictCursor, IterMutated, PyDict};
use ap_obj::value::Value;

fn smi(v: i64) -> Value {
    Value::Int(ap_obj::Int::Smi(v))
}

fn mk(keys: &[i64]) -> Gc<PyDict> {
    let d = PyDict::new();
    for k in keys {
        d.set(smi(*k), smi(*k * 10)).unwrap();
    }
    d
}

use ap_obj::int::Gc;

/// Drain a cursor to its end, collecting keys + the terminal verdict.
fn drain(d: &Gc<PyDict>, c: &mut DictCursor) -> (Vec<i64>, Result<(), IterMutated>) {
    let mut got = Vec::new();
    loop {
        match d.next_key(c) {
            Ok(Some(v)) => got.push(v.as_int().and_then(|i| i.to_i64()).unwrap()),
            Ok(None) => return (got, Ok(())),
            Err(e) => return (got, Err(e)),
        }
    }
}

fn as_i64(v: &Option<Value>) -> i64 {
    v.as_ref()
        .and_then(|v| v.as_int().and_then(|i| i.to_i64()))
        .unwrap()
}

// ---------------------------------------------------------------------------
// 1. Plain iteration: insertion order, exact elements, clean exhaustion.
// ---------------------------------------------------------------------------
#[test]
fn plain_iteration_insertion_order_clean_end() {
    let d = mk(&[3, 1, 2]);
    let mut c = d.dict_cursor();
    let (got, end) = drain(&d, &mut c);
    assert_eq!(got, vec![3, 1, 2], "insertion order preserved");
    assert!(end.is_ok(), "clean exhaustion is not an error");
    // Disarmed: re-pull after exhaustion answers None even post-mutation.
    d.set(smi(99), smi(99)).unwrap();
    assert!(
        matches!(d.next_key(&mut c), Ok(None)),
        "exhausted cursor is disarmed"
    );
}

// ---------------------------------------------------------------------------
// 2. THE KEY DISTINCTION: set-existing is CPython-legal mid-iteration.
// ---------------------------------------------------------------------------
#[test]
fn set_existing_key_mid_iteration_continues() {
    let d = mk(&[1, 2, 3, 4]);
    let mut c = d.dict_cursor();
    assert_eq!(as_i64(&d.next_key(&mut c).unwrap()), 1);
    // Overwrite an EXISTING key (epoch bumps, count unchanged): legal.
    d.set(smi(2), smi(999)).unwrap();
    assert_eq!(
        as_i64(&d.next_key(&mut c).unwrap()),
        2,
        "set-existing must NOT raise (CPython di_used unchanged)"
    );
    let (rest, end) = drain(&d, &mut c);
    assert_eq!(rest, vec![3, 4]);
    assert!(end.is_ok());
    // Overwritten VALUE visible through a fresh view (keys unaffected).
    let v = d.get(&smi(2)).unwrap();
    assert!(ap_obj::dict::values_eq(&v, &smi(999)));
}

// ---------------------------------------------------------------------------
// 3. Size-changing mutations reject at the NEXT pull, sticky.
// ---------------------------------------------------------------------------
#[test]
fn insert_new_key_rejects_next_pull_sticky() {
    let d = mk(&[1, 2, 3]);
    let mut c = d.dict_cursor();
    assert_eq!(as_i64(&d.next_key(&mut c).unwrap()), 1);
    d.set(smi(4), smi(40)).unwrap(); // size change
    let r = d.next_key(&mut c);
    assert!(
        r.is_err(),
        "insert mid-iteration must reject at the next pull"
    );
    // Sticky: later pulls keep rejecting (CPython di_used = -1).
    assert!(d.next_key(&mut c).is_err(), "sticky after first rejection");
    assert!(d.next_key(&mut c).is_err(), "sticky forever");
    // Restoring the size does NOT unpoison.
    let _ = d.pop(&smi(4));
    assert!(
        d.next_key(&mut c).is_err(),
        "size restored but still poisoned"
    );
}

#[test]
fn del_key_rejects_next_pull() {
    let d = mk(&[1, 2, 3]);
    let mut c = d.dict_cursor();
    assert_eq!(as_i64(&d.next_key(&mut c).unwrap()), 1);
    assert!(d.pop(&smi(3)).unwrap().is_some(), "del existing = mutation");
    assert!(d.next_key(&mut c).is_err());
}

#[test]
fn popitem_rejects_next_pull() {
    let d = mk(&[1, 2, 3]);
    let mut c = d.dict_cursor();
    assert!(d.popitem().is_some());
    assert!(d.next_key(&mut c).is_err(), "popitem = size change");
}

#[test]
fn pop_absent_key_is_not_a_mutation() {
    let d = mk(&[1, 2, 3]);
    let mut c = d.dict_cursor();
    assert!(
        d.pop(&smi(77)).unwrap().is_none(),
        "absent pop returns None"
    );
    // No epoch bump on a miss -> next pull succeeds.
    assert_eq!(as_i64(&d.next_key(&mut c).unwrap()), 1);
    let (rest, end) = drain(&d, &mut c);
    assert_eq!(rest, vec![2, 3]);
    assert!(end.is_ok());
}

// ---------------------------------------------------------------------------
// 4. del + re-insert (net count unchanged) resumes; re-appended at END.
// ---------------------------------------------------------------------------
#[test]
fn del_then_reinsert_same_size_resumes() {
    let d = mk(&[1, 2, 3, 4]);
    let mut c = d.dict_cursor();
    assert_eq!(as_i64(&d.next_key(&mut c).unwrap()), 1);
    assert!(d.pop(&smi(4)).unwrap().is_some());
    d.set(smi(5), smi(50)).unwrap(); // count back to 4
                                     // CPython 3.14.7 probed: resumes (no error); remainder is the live
                                     // entries in position order with the re-appended entry at the end.
    let (rest, end) = drain(&d, &mut c);
    assert_eq!(rest, vec![2, 3, 5], "re-appended entry yields at the end");
    assert!(end.is_ok());
}

// ---------------------------------------------------------------------------
// 5. Mutation BEFORE the first pull rejects at pull 0.
// ---------------------------------------------------------------------------
#[test]
fn mutation_before_first_pull_rejects_at_pull_zero() {
    let d = mk(&[1, 2, 3]);
    let mut c = d.dict_cursor();
    d.set(smi(9), smi(90)).unwrap();
    assert!(
        d.next_key(&mut c).is_err(),
        "CPython rejects at the first next()"
    );
}

// ---------------------------------------------------------------------------
// 6. Empty dict: immediate clean exhaustion, disarmed thereafter.
// ---------------------------------------------------------------------------
#[test]
fn empty_dict_clean_exhaustion() {
    let d = PyDict::new();
    let mut c = d.dict_cursor();
    assert!(
        matches!(d.next_key(&mut c), Ok(None)),
        "empty dict exhausts immediately"
    );
    d.set(smi(1), smi(1)).unwrap();
    assert!(
        matches!(d.next_key(&mut c), Ok(None)),
        "disarmed: post-exhaustion mutation raises nothing"
    );
}

// ---------------------------------------------------------------------------
// 7. Re-iteration stamps a FRESH cursor (each iter() call is independent).
// ---------------------------------------------------------------------------
#[test]
fn re_iteration_fresh_cursor() {
    let d = mk(&[1, 2]);
    let mut c1 = d.dict_cursor();
    assert_eq!(as_i64(&d.next_key(&mut c1).unwrap()), 1);
    // Second iter(): independent stamp, full iteration.
    let mut c2 = d.dict_cursor();
    let (got, end) = drain(&d, &mut c2);
    assert_eq!(got, vec![1, 2]);
    assert!(end.is_ok());
    // c1 still poisoned-able independently; c2 unaffected.
    d.set(smi(3), smi(30)).unwrap();
    assert!(
        d.next_key(&mut c1).is_err(),
        "old cursor sees the size change"
    );
    let mut c3 = d.dict_cursor();
    let (got3, _) = drain(&d, &mut c3);
    assert_eq!(got3, vec![1, 2, 3]);
}

// ---------------------------------------------------------------------------
// 8. Exhaustion DISARMS even against later real mutations (CPython
//    di->di_dict = NULL; probed: del/insert after a completed loop never
//    raise on re-pulls).
// ---------------------------------------------------------------------------
#[test]
fn exhaustion_disarms_against_later_mutations() {
    let d = mk(&[1, 2, 3]);
    let mut c = d.dict_cursor();
    let (got, end) = drain(&d, &mut c);
    assert_eq!(got, vec![1, 2, 3]);
    assert!(end.is_ok());
    assert!(d.pop(&smi(1)).unwrap().is_some());
    d.set(smi(9), smi(90)).unwrap();
    assert!(d.popitem().is_some());
    assert!(
        matches!(d.next_key(&mut c), Ok(None)),
        "disarmed cursor never re-validates"
    );
}

// ---------------------------------------------------------------------------
// 9. Str-key domain: same contract, values preserved (iteration yields
//    key handles, not copies of values).
// ---------------------------------------------------------------------------
#[test]
fn str_keys_same_contract() {
    let d = PyDict::new();
    for k in ["a", "b", "c"] {
        d.set(Value::Str(ap_obj::PyString::new(k)), smi(1)).unwrap();
    }
    let mut c = d.dict_cursor();
    let k1 = d.next_key(&mut c).unwrap().unwrap();
    match k1 {
        Value::Str(s) => assert_eq!(s.as_str(), "a"),
        other => panic!("expected str key, got {:?}", other.type_name()),
    }
    d.set(Value::Str(ap_obj::PyString::new("b")), smi(2))
        .unwrap();
    let k2 = d.next_key(&mut c).unwrap().unwrap();
    match k2 {
        Value::Str(s) => assert_eq!(s.as_str(), "b"),
        other => panic!("expected str key, got {:?}", other.type_name()),
    }
    d.set(Value::Str(ap_obj::PyString::new("z")), smi(26))
        .unwrap();
    assert!(d.next_key(&mut c).is_err());
}

// ---------------------------------------------------------------------------
// 10. Snapshot-on-pull economy: a cursor carries no heap Values (the old
//     snapshot pinned len(d) clones for the iterator's life). Structural
//     pin: DictCursor is Copy + sized on integers/flags only.
// ---------------------------------------------------------------------------
#[test]
fn cursor_is_a_cheap_value_type() {
    fn assert_copy<T: Copy + std::fmt::Debug + PartialEq>() {}
    assert_copy::<DictCursor>();
    assert_copy::<IterMutated>();
    // No heap handle in the layout: must be far below a boxed Value.
    assert!(
        std::mem::size_of::<DictCursor>() <= 4 * std::mem::size_of::<u64>(),
        "cursor must stay a small integer/flag record, got {} bytes",
        std::mem::size_of::<DictCursor>()
    );
}
