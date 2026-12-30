use std::path::PathBuf;

use laravel::testing::prelude::*;
use laravel_rust_modules::{Compiled, Modules, ModulesServiceProvider, Statuses};

fn broken_file(test: &str) -> PathBuf {
    let file = std::env::temp_dir().join(format!("laravel-modules-statuses-{}-{test}.json", std::process::id()));
    std::fs::write(&file, r#"{ "Billing": false,"#).unwrap();
    file
}

#[test]
fn a_damaged_statuses_file_is_an_error() {
    let file = broken_file("read");

    let error = Statuses::read(&file).unwrap_err().to_string();
    assert!(error.contains(file.to_str().unwrap()), "{error}");

    std::fs::remove_file(file).unwrap();
}

#[laravel::test]
async fn a_damaged_statuses_file_enables_nothing_and_stops_the_boot() {
    let file = broken_file("boot");
    let modules = Modules::load_from(
        vec![Compiled {
            name: "Billing",
            crate_name: "billing",
            manifest: r#"{ "name": "Billing" }"#,
        }],
        "Modules",
        &file,
    );

    assert!(modules.enabled().is_empty());

    let error = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(move |providers| {
            providers.add(ModulesServiceProvider::new(modules.clone()));
        })
        .create()
        .boot()
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains(file.to_str().unwrap()), "{error}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{ "Billing": false,"#);

    std::fs::remove_file(file).unwrap();
}
