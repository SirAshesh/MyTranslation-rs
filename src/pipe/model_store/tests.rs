use super::*;

const TEST_SPEC: ModelSpec = ModelSpec {
    file_name: "model_store_test.onnx",
    url: "http://127.0.0.1:9/unused",
    sha256: "0000000000000000000000000000000000000000000000000000000000000000",
    size_bytes: 1024,
};

#[test]
fn installed_path_requires_exact_size() {
    let dir = std::env::temp_dir().join("model_store_size_check");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(TEST_SPEC.file_name), b"truncated").unwrap();

    assert!(TEST_SPEC.installed_path(&dir).is_none());
    fs::write(dir.join(TEST_SPEC.file_name), vec![0u8; 1024]).unwrap();
    assert!(TEST_SPEC.installed_path(&dir).is_some());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn verify_sha256_deletes_mismatching_file() {
    let dir = std::env::temp_dir().join("model_store_hash_check");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("model.onnx");
    fs::write(&path, b"not the model").unwrap();

    assert!(verify_sha256(&path, TEST_SPEC.sha256).is_err());
    assert!(!path.exists());
    fs::remove_dir_all(&dir).unwrap();
}
