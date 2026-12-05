// Diagnostic: why would a committed row fail validation on the very next read?
use ap_obj::dict::PyDict;
use ap_obj::value::Value;

#[test]
fn diag_row_persists_across_reads() {
    std::env::set_var("APX_DICT_PROBE_STATS", "1");
    let d = PyDict::new();
    d.set(
        Value::Int(ap_obj::Int::Smi(7)),
        Value::Int(ap_obj::Int::Smi(42)),
    )
    .unwrap();
    let k = Value::Int(ap_obj::Int::Smi(7));
    let h = ap_obj::hash::py_hash(&k).unwrap() as u64;
    let e0 = d.mutation_epoch();
    let _ = d.probe_cache_get_hashed(&k, h); // locked + commit
    let e1 = d.mutation_epoch();
    let (hits, locked) = ap_obj::dict::probe_cache_stats();
    eprintln!("after warm: epoch {e0}->{e1} hits={hits} locked={locked}");
    let _ = d.probe_cache_get_hashed(&k, h);
    let (hits, locked) = ap_obj::dict::probe_cache_stats();
    eprintln!(
        "after 2nd:  hits={hits} locked={locked} epoch={}",
        d.mutation_epoch()
    );
    let _ = d.probe_cache_get_hashed(&k, h);
    let (hits, locked) = ap_obj::dict::probe_cache_stats();
    eprintln!("after 3rd:  hits={hits} locked={locked}");
    assert!(hits >= 1, "row must validate on a repeat read");
}
