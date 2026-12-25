use somatic_core::build_example_somatic_m1;
use std::path::PathBuf;

fn main() {
    let out_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("examples/somatic-m1-controller.somatic.json"));

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).expect("create output directory");
    }

    let project = build_example_somatic_m1();
    let json = project.to_json_pretty().expect("serialize example project");
    std::fs::write(&out_path, format!("{json}\n")).expect("write example file");
    println!("Wrote example project to {}", out_path.display());
}
