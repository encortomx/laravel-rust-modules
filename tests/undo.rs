use std::path::PathBuf;

use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use laravel_rust_modules::{Modules, ModulesServiceProvider};

const QUESTION: &str = "Are you sure you want to run this command?";
const CREATE: &str = r#"tx.schema().create("posts", |table| { table.id(); }).await"#;

/// A `Blog` module on disk whose migrations already ran, removed when the test ends.
struct Blog(PathBuf);

impl Blog {
    fn new(test: &str) -> Self {
        let root = std::env::temp_dir().join(format!("laravel-modules-undo-{}-{test}", std::process::id()));
        let blog = root.join("Blog");
        std::fs::create_dir_all(blog.join("database/migrations")).unwrap();
        std::fs::write(blog.join("Cargo.toml"), "").unwrap();
        Self(root)
    }

    fn app(&self, environment: &str) -> Application {
        self.configure(environment).create()
    }

    fn configure(&self, environment: &str) -> ApplicationBuilder {
        Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_envs([
                ("APP_ENV", environment),
                ("DB_CONNECTION", "sqlite"),
                ("DATABASE_URL", "sqlite::memory:"),
                ("MODULES_PATH", self.0.to_str().unwrap()),
            ])
            .with_providers(|providers| {
                providers.add(ModulesServiceProvider::new(Modules::default()));
            })
    }

    async fn ran(&self, name: &str, source: &str) -> laravel::Result<()> {
        std::fs::write(self.0.join(format!("Blog/database/migrations/{name}.rs")), source)?;

        let connection = db::default_connection()?;
        if !connection.schema().has_table("migrations").await? {
            connection
                .schema()
                .create("migrations", |table| {
                    table.id();
                    table.string("migration");
                    table.integer("batch");
                })
                .await?;
            connection
                .schema()
                .create("posts", |table| {
                    table.id();
                })
                .await?;
        }
        db::query!("INSERT INTO migrations (migration, batch) VALUES ({name}, 1)")
            .insert()
            .await?;

        Ok(())
    }
}

impl Drop for Blog {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn posts_exist(app: &Application) -> laravel::Result<bool> {
    app.scope(async || db::default_connection()?.schema().has_table("posts").await)
        .await
}

#[laravel::test]
async fn undoing_in_production_asks_first() -> laravel::Result<()> {
    let blog = Blog::new("asks");
    let app = blog.app("production");
    app.scope(async || blog.ran("create_posts_table", CREATE).await).await?;

    for command in ["rollback", "reset", "refresh", "fresh"] {
        app.command(&format!("module:migrate-{command} Blog"))
            .expects_confirmation(QUESTION, false)
            .await
            .assert_exit_code(1);
        assert!(posts_exist(&app).await?, "`{command}` dropped the table");
    }

    Ok(())
}

#[laravel::test]
async fn force_undoes_in_production_without_asking() -> laravel::Result<()> {
    let blog = Blog::new("force");
    let app = blog.app("production");
    app.scope(async || blog.ran("create_posts_table", CREATE).await).await?;

    app.command("module:migrate-reset Blog --force")
        .await
        .assert_successful();
    assert!(!posts_exist(&app).await?);

    Ok(())
}

#[laravel::test]
async fn undoing_outside_production_does_not_ask() -> laravel::Result<()> {
    let blog = Blog::new("local");
    let app = blog.app("testing");
    app.scope(async || blog.ran("create_posts_table", CREATE).await).await?;

    app.command("module:migrate-rollback Blog").await.assert_successful();
    assert!(!posts_exist(&app).await?);

    Ok(())
}

#[laravel::test]
async fn only_forget_skips_migrations_that_cannot_be_undone() -> laravel::Result<()> {
    let blog = Blog::new("forget");
    let app = blog.app("testing");
    app.scope(async || {
        blog.ran("alter_posts_table", r#"tx.schema().alter("posts", |_| {}).await"#)
            .await
    })
    .await?;

    app.command("module:migrate-reset Blog --force")
        .await
        .assert_exit_code(1);
    app.command("module:migrate-reset Blog --forget")
        .await
        .assert_successful();
    assert!(posts_exist(&app).await?);

    Ok(())
}
