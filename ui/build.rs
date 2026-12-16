use std::{collections::HashMap, path::PathBuf};



fn main() {
    let libraries = HashMap::from([
        ("lucide".into(), PathBuf::from(lucide_slint::lib())),
        ("lucide-lab".into(), PathBuf::from(lucide_slint::lib_lab())),
    ]);
    let config = slint_build::CompilerConfiguration::new().with_style("cosmic-dark".into()).with_library_paths(libraries);
    slint_build::compile_with_config("components/windows/editor_v2_b.slint", config).unwrap();
}
