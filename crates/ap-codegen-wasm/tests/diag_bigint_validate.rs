// leaf wasm-bigint continuation: validate a scratch wasm file ($DIAG_SRC).
#[ignore = "developer scratch tool: validates $DIAG_SRC"]
#[test]
fn diag_bigint_validate() {
    let path = std::env::var("DIAG_SRC").unwrap_or("/tmp/bigint2/all8.wasm".into());
    let bytes = std::fs::read(&path).unwrap();
    let mut validator = wasmparser::Validator::new_with_features(
        wasmparser::WasmFeatures::default()
            | wasmparser::WasmFeatures::EXCEPTIONS
            | wasmparser::WasmFeatures::GC,
    );
    match validator.validate_all(&bytes) {
        Ok(_) => println!("VALID"),
        Err(e) => println!("INVALID: {e}"),
    }
}
