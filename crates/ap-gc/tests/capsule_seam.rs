use ap_obj::object::PyObject;
use ap_obj::value::Value;
use ap_obj::ObjKind;

#[test]
fn capsule_bridge_seam_roundtrip() {
    // Install the seam (ap-gc unit context: closureless fn pointers).
    static HAS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static FIRED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    fn has(v: &Value) -> bool {
        matches!(v, Value::Obj(o) if o.kind == ObjKind::Opaque && o.name == "PyCapsule")
            && HAS.swap(true, std::sync::atomic::Ordering::SeqCst)
    }
    fn fire(_v: &Value) {
        FIRED.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    HAS.store(true, std::sync::atomic::Ordering::SeqCst);
    ap_gc::set_capsule_bridge(has, fire);
    let cap = PyObject::new(ObjKind::Opaque, "PyCapsule");
    let v = Value::Obj(cap);
    assert!(
        ap_gc::capsule_has_dtor_probe(&v),
        "has_del must answer true for capsule"
    );
    ap_gc::capsule_fire_probe(&v);
    assert!(
        FIRED.load(std::sync::atomic::Ordering::SeqCst),
        "fire must dispatch"
    );
}
