use somatic_core::ComponentRegistry;
use somatic_kicad::build_kicad_example_project;
use std::path::PathBuf;

fn main() {
    let out_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("examples/somatic-m1.somatic.json"));

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).expect("create examples directory");
    }

    let registry = ComponentRegistry::with_builtins();
    let project = build_kicad_example_project(&registry);
    let json = project.to_json_pretty().expect("serialize v2 project");
    std::fs::write(&out_path, format!("{json}\n")).expect("write project json");
    println!(
        "Wrote KiCad-backed Somatic project to {}",
        out_path.display()
    );
}
