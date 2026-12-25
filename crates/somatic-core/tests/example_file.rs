use somatic_core::{ComponentRegistry, PROJECT_FORMAT_VERSION, SomaticProject, validate_project};
use std::path::Path;

#[test]
fn bundled_example_project_file_loads_and_validates_cleanly() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let example_path = manifest_dir.join("../../examples/somatic-m1-controller.somatic.json");
    let project = SomaticProject::load_from_path(&example_path)
        .expect("load examples/somatic-m1-controller.somatic.json");

    assert_eq!(project.format_version, PROJECT_FORMAT_VERSION);
    assert!(project.layout.components.len() >= 24);
    assert_eq!(project.behaviour.layers.len(), 3);
    assert_eq!(project.runtime.effects.len(), 3);

    let mut registry = ComponentRegistry::with_builtins();
    registry.load_custom_definitions(&project.custom_definitions);
    let report = validate_project(&project, &registry);
    assert!(
        report.is_valid(),
        "Bundled example file failed validation: {:#?}",
        report.diagnostics
    );
    assert_eq!(report.warning_count(), 0);
}
