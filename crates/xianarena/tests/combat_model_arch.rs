use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn entity_skill_transformer_py_compile_and_full_unit_suite_pass() {
    let root = workspace_root();
    let ml_dir = root.join("ml/combat_model");

    // 1. Verify syntax of all Python modules (including PyTorch nn.Module definition)
    let py_files = [
        ml_dir.join("__init__.py"),
        ml_dir.join("config.py"),
        ml_dir.join("weights_io.py"),
        ml_dir.join("numpy_model.py"),
        ml_dir.join("torch_model.py"),
        ml_dir.join("test_combat_model.py"),
    ];
    for f in &py_files {
        assert!(f.exists(), "missing combat_model module: {}", f.display());
    }
    let compile_out = Command::new("python3")
        .arg("-m")
        .arg("py_compile")
        .args(&py_files)
        .output()
        .expect("execute python3 -m py_compile");
    assert!(
        compile_out.status.success(),
        "py_compile failed:\n{}",
        String::from_utf8_lossy(&compile_out.stderr)
    );

    // 2. Run the full 7-gate forward/backward/mask/CTDE/real-overfit/ONNX unit test suite
    let test_out = Command::new("python3")
        .arg(ml_dir.join("test_combat_model.py"))
        .output()
        .expect("execute test_combat_model.py");
    let stdout = String::from_utf8_lossy(&test_out.stdout);
    let stderr = String::from_utf8_lossy(&test_out.stderr);
    println!("{stdout}\n{stderr}");
    assert!(
        test_out.status.success(),
        "ml/combat_model/test_combat_model.py failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
}
