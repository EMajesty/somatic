use somatic_core::ComponentRegistry;
use somatic_kicad::{build_kicad_example_project, build_modular_example_project};
use std::path::PathBuf;

fn main() {
    let registry = ComponentRegistry::with_builtins();

    let m1_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("examples/somatic-m1.somatic.json"));
    let mod_path = std::env::args()
        .nth(2)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("examples/somatic-modular.somatic.json"));

    for (path, project) in [
        (&m1_path, build_kicad_example_project(&registry)),
        (&mod_path, build_modular_example_project(&registry)),
    ] {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create examples directory");
        }
        let json = project.to_json_pretty().expect("serialize v3 project");
        std::fs::write(path, format!("{json}\n")).expect("write project json");
        println!("Wrote KiCad-backed Somatic project to {}", path.display());
    }
}
