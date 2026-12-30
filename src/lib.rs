//! Modular applications for Laravel for Rust, in the style of `nwidart/laravel-modules`.
//!
//! Each module is a crate in `Modules/<Name>/` with its own service provider, migrations, routes,
//! models, seeders, views, pages, and tests. The application lists its modules once, with the
//! [`modules!`] macro, and loads the enabled ones in priority order:
//!
//! ```ignore
//! // src/modules.rs
//! laravel_rust_modules::modules! {
//!     blog::BlogServiceProvider,
//! }
//!
//! // src/app.rs
//! Application::configure()
//!     .with_providers(modules::providers)
//!     .with_seeders(|seeders, _| modules::seeders(seeders))
//!     .with_migrations(modules::migrations(migrations()))
//! ```

mod activator;
mod commands;
pub mod config;
pub mod events;
mod manifest;
mod repository;
mod support;

use std::path::PathBuf;

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

pub use activator::Statuses;
pub use config::ModulesConfig;
pub use manifest::Manifest;
pub use repository::{Compiled, Module, Modules};

use crate::events::{ModuleBooted, ModuleRegistered};

/// Set by `module:migrate` and friends so that a run sees only the named modules' migrations.
pub const ONLY_ENV: &str = "LARAVEL_MODULES_ONLY";

/// Registers the `module:*` commands and the [`Modules`] service.
pub struct ModulesServiceProvider {
    modules: Modules,
}

impl ModulesServiceProvider {
    pub fn new(modules: Modules) -> Self {
        Self { modules }
    }
}

impl ServiceProvider for ModulesServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(self.modules.clone());
        app.discover(env!("CARGO_CRATE_NAME"));
    }

    async fn boot(&self, _app: &Container) -> laravel::Result<()> {
        self.modules.check_statuses()?;

        for module in self.modules.enabled() {
            ModuleRegistered {
                module: module.name().to_owned(),
            }
            .dispatch()
            .await?;
        }
        for module in self.modules.enabled() {
            ModuleBooted {
                module: module.name().to_owned(),
            }
            .dispatch()
            .await?;
        }

        Ok(())
    }
}

/// The path of a module's folder, or of a path inside it, like nwidart's `module_path()`.
pub fn module_path(module: &str, path: &str) -> PathBuf {
    let root = std::env::var("MODULES_PATH").unwrap_or_else(|_| "Modules".to_owned());
    let folder = PathBuf::from(root).join(laravel::str::Str::studly(module));

    if path.is_empty() { folder } else { folder.join(path) }
}

/// The URL of a module asset written as `module:path`, like nwidart's `Module::asset()`.
pub fn module_asset(asset: &str) -> String {
    let (module, path) = asset.split_once(':').unwrap_or(("", asset));
    format!("/vendor/{}/{}", module.to_lowercase(), path.trim_start_matches('/'))
}

/// Lists the application's modules. `module:make` and `module:delete` keep the list up to date.
///
/// It defines `providers`, `seeders`, `seed`, `migrations`, and `compiled` in the module it's
/// called from.
#[macro_export]
macro_rules! modules {
    ($($module:ident :: $provider:ident),* $(,)?) => {
        /// Every module compiled into the application.
        pub fn compiled() -> ::std::vec::Vec<$crate::Compiled> {
            ::std::vec![$(
                $crate::Compiled {
                    name: $module::NAME,
                    crate_name: ::std::stringify!($module),
                    manifest: $module::MANIFEST,
                },
            )*]
        }

        /// Register the module system and every enabled module's provider, in priority order.
        pub fn providers(providers: &mut $crate::__private::Providers) {
            let modules = $crate::__private::load(compiled(), ::std::env!("CARGO_MANIFEST_DIR"));
            providers.add($crate::ModulesServiceProvider::new(modules.clone()));

            for module in $crate::__private::booting(&modules) {
                $(
                    if module.name() == $module::NAME {
                        providers.add($module::$provider);
                    }
                )*
            }
        }

        /// Make every enabled module's seeders available to `db:seed`.
        pub fn seeders(seeders: &mut $crate::__private::Seeders) {
            let modules = $crate::__private::load(compiled(), ::std::env!("CARGO_MANIFEST_DIR"));
            for module in $crate::__private::booting(&modules) {
                seeders.discover(module.crate_name());
            }
        }

        /// Run every enabled module's default seeder, in priority order.
        pub async fn seed() -> $crate::__private::Result<()> {
            let modules = $crate::__private::load(compiled(), ::std::env!("CARGO_MANIFEST_DIR"));
            for module in $crate::__private::booting(&modules) {
                $(
                    if module.name() == $module::NAME {
                        $module::seeders::$module().await?;
                    }
                )*
            }
            Ok(())
        }

        /// The application's own migrations, left out while a `module:migrate` run targets modules.
        pub fn migrations(app: $crate::__private::Migrations) -> $crate::__private::Migrations {
            if $crate::__private::only().is_some() { ::std::default::Default::default() } else { app }
        }
    };
}

#[doc(hidden)]
pub mod __private {
    pub use laravel::Result;
    pub use laravel::db::{Migrations, Seeders};
    pub use laravel::foundation::Providers;

    use std::path::{Path, PathBuf};

    use crate::repository::{STATUSES_FILE, env_or};
    use crate::{Compiled, Module, Modules, ONLY_ENV};

    /// Like [`Modules::load`], also looking for the statuses file in the application's folder: a
    /// module's own tests run from the module's folder.
    pub fn load(compiled: Vec<Compiled>, application: impl AsRef<Path>) -> Modules {
        let file = PathBuf::from(env_or("MODULES_STATUSES_FILE", STATUSES_FILE));
        let in_application = application.as_ref().join(&file);
        let file = if !file.exists() && in_application.exists() {
            in_application
        } else {
            file
        };

        Modules::load_from(compiled, env_or("MODULES_PATH", "Modules"), file)
    }

    /// The modules `module:migrate` and friends restrict a run to, if any.
    pub fn only() -> Option<Vec<String>> {
        let only = std::env::var(ONLY_ENV).ok()?;
        Some(only.split(',').map(|name| name.trim().to_lowercase()).collect())
    }

    /// The enabled modules to load, in priority order.
    pub fn booting(modules: &Modules) -> Vec<&Module> {
        let only = only();
        modules
            .enabled()
            .into_iter()
            .filter(|module| {
                only.as_ref()
                    .is_none_or(|only| only.iter().any(|name| name == "*" || *name == module.lower_name()))
            })
            .collect()
    }
}
