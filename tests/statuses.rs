use std::path::PathBuf;

use laravel::testing::prelude::*;
use laravel_rust_modules::{__private, Compiled, Modules, ModulesServiceProvider, Statuses};

fn broken_file(test: &str) -> PathBuf {
    let file = std::env::temp_dir().join(format!("laravel-modules-statuses-{}-{test}.json", std::process::id()));
    std::fs::write(&file, r#"{ "Billing": false,"#).unwrap();
    file
}

fn billing() -> Vec<Compiled> {
    vec![Compiled {
        name: "Billing",
        crate_name: "billing",
        manifest: r#"{ "name": "Billing" }"#,
    }]
}

async fn boot(modules: Modules) -> laravel::Result<()> {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(move |providers| {
            providers.add(ModulesServiceProvider::new(modules.clone()));
        })
        .create()
        .boot()
        .await
        .map(drop)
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
    let modules = Modules::load_from(billing(), "Modules", &file);

    assert!(modules.enabled().is_empty());

    let error = boot(modules).await.unwrap_err().to_string();
    assert!(error.contains(file.to_str().unwrap()), "{error}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{ "Billing": false,"#);

    std::fs::remove_file(file).unwrap();
}

#[test]
fn a_status_is_found_ignoring_case_and_kept_once() {
    let file = std::env::temp_dir().join(format!("laravel-modules-statuses-{}-case.json", std::process::id()));
    std::fs::write(&file, r#"{ "Billing": false, "billing": true }"#).unwrap();
    assert!(!Statuses::read(&file).unwrap().is_enabled("Billing"));

    std::fs::write(&file, r#"{ "billing": true }"#).unwrap();
    let mut statuses = Statuses::read(&file).unwrap();
    assert!(statuses.is_enabled("Billing"));

    statuses.set("Billing", false);
    statuses.write(&file).unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "{\n    \"Billing\": false\n}\n"
    );

    statuses.remove("BILLING");
    statuses.write(&file).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}\n");

    std::fs::remove_file(file).unwrap();
}

#[laravel::test]
async fn a_missing_statuses_file_stops_the_boot_only_when_there_are_modules() {
    let file = std::env::temp_dir().join(format!("laravel-modules-statuses-{}-missing.json", std::process::id()));

    let error = boot(Modules::load_from(billing(), "Modules", &file))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains(file.to_str().unwrap()), "{error}");

    boot(Modules::load_from(Vec::new(), "Modules", &file)).await.unwrap();
}

#[test]
fn the_statuses_file_is_found_in_the_application_folder() {
    let application = std::env::temp_dir().join(format!("laravel-modules-application-{}", std::process::id()));
    std::fs::create_dir_all(&application).unwrap();
    std::fs::write(application.join("modules_statuses.json"), r#"{ "Billing": true }"#).unwrap();

    assert!(__private::load(billing(), &application).is_enabled("Billing"));

    std::fs::remove_dir_all(application).unwrap();
}
