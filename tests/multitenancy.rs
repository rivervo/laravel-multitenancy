//! A port of the PHP package's `TenantTest`, `SwitchTenantDatabaseTest`, `DomainTenantFinderTest`,
//! `NeedsTenantTest`, `EnsureValidTenantSessionTest`, tenant-aware job tests and
//! `TenantsArtisanCommandTest`, where they map, on SQLite.

use std::path::PathBuf;
use std::sync::Mutex;

use laravel::config::database::{ConnectionConfig, Database};
use laravel::console::{Console, clap};
use laravel::event;
use laravel::foundation::ApplicationBuilder;
use laravel::model::create;
use laravel::queue::{IntoMiddleware, Queueable, job};
use laravel::testing::prelude::*;
use laravel_multitenancy::events::{
    ForgettingCurrentTenantEvent, ForgotCurrentTenantEvent, MadeTenantCurrentEvent, MakingTenantCurrentEvent,
    TenantNotFoundForRequestEvent,
};
use laravel_multitenancy::{
    DomainTenantFinder, EnsureValidTenantSession, InvalidConfiguration, Landlord, MultitenancyConfig,
    MultitenancyServiceProvider, NeedsTenant, SwitchTenantDatabaseTask, Tenant, tenant_aware,
};
use serde_json::json;

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("laravel-multitenancy-tests");
    std::fs::create_dir_all(&dir).expect("a temp dir");
    dir
}

fn configure() -> ApplicationBuilder {
    let template = format!("sqlite://{}/template.sqlite?mode=rwc", temp_dir().display());
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("DATABASE_URL", "sqlite::memory:")])
        .with_providers(|providers| {
            providers.add(
                MultitenancyServiceProvider::new()
                    .tenant_finder(DomainTenantFinder)
                    .switch_tenant_task(SwitchTenantDatabaseTask),
            );
        })
        .with_config(move |config, _| {
            config
                .section_mut::<Database>()
                .add_connection("tenant", ConnectionConfig::new(template.clone()));
            config
                .section_mut::<MultitenancyConfig>()
                .tenant_database_connection_name = Some("tenant".to_owned());
        })
        .with_commands(|commands, _| {
            commands.add::<TenantNoop>();
        })
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.get("/current", async || {
                    Tenant::current().map_or_else(|| "none".to_owned(), |tenant| tenant.name)
                });
                route.get("/needs-tenant", async || "ok").middleware(NeedsTenant);
            });
            routing.web(|route| {
                route
                    .get("/session", async || "ok")
                    .middleware((NeedsTenant, EnsureValidTenantSession));
            });
        })
        .refresh_database()
}

fn app() -> Application {
    configure().create()
}

fn app_with_landlord_tenant_connection() -> Application {
    configure()
        .with_config(|config, _| {
            config
                .section_mut::<MultitenancyConfig>()
                .tenant_database_connection_name = None;
        })
        .create()
}

/// `Tenant::factory()->create()`, with its own SQLite database.
async fn make_tenant(name: &str) -> Tenant {
    let suffix = laravel::str::random(8).to_lowercase();
    let database = temp_dir().join(format!("{name}_{suffix}.sqlite"));
    let (name, domain, database) = (
        name.to_owned(),
        format!("{name}-{suffix}.test"),
        database.display().to_string(),
    );
    Tenant::on_landlord(async move { create!(Tenant { name, domain, database }).await })
        .await
        .expect("a tenant")
}

async fn tenant_database_rows(tenant: &Tenant) -> laravel::Result<i64> {
    let connection = laravel::db::connection(&SwitchTenantDatabaseTask::connection_name(tenant))?;
    laravel::db::query!(connection, "CREATE TABLE IF NOT EXISTS marks (id INTEGER PRIMARY KEY)")
        .statement()
        .await?;
    laravel::db::query!(connection, "INSERT INTO marks DEFAULT VALUES")
        .statement()
        .await?;
    Ok(laravel::db::query!(connection, "SELECT COUNT(*) FROM marks")
        .scalar::<i64>()
        .await?
        .unwrap_or_default())
}

#[laravel::test(app = app)]
async fn can_get_check_and_forget_the_current_tenant(_app: Application) -> laravel::Result<()> {
    let tenant = make_tenant("acme").await;
    let another = make_tenant("other").await;
    assert!(Tenant::current().is_none());
    assert!(!Tenant::check_current());

    tenant.make_current().await?;
    assert_eq!(Tenant::current().map(|current| current.id), Some(tenant.id));
    assert!(tenant.is_current() && !another.is_current());
    assert_eq!(laravel::context::get::<i64>("tenantId"), Some(tenant.id));

    another.make_current().await?;
    assert!(!tenant.is_current() && another.is_current());

    let forgotten = Tenant::forget_current().await?;
    assert_eq!(forgotten.map(|forgotten| forgotten.id), Some(another.id));
    assert!(!Tenant::check_current());
    assert_eq!(laravel::context::get::<i64>("tenantId"), None);
    Ok(())
}

#[laravel::test(app = app)]
async fn fires_events_when_making_current_and_forgetting(_app: Application) -> laravel::Result<()> {
    let tenant = make_tenant("acme").await;
    let events = event::fake();

    Tenant::forget_current().await?;
    events.assert_not_dispatched::<ForgettingCurrentTenantEvent>();

    tenant.make_current().await?;
    events.assert_dispatched_where::<MakingTenantCurrentEvent>(|event| event.tenant.id == tenant.id);
    events.assert_dispatched_where::<MadeTenantCurrentEvent>(|event| event.tenant.id == tenant.id);
    events.assert_not_dispatched::<ForgotCurrentTenantEvent>();

    Tenant::forget_current().await?;
    events.assert_dispatched::<ForgettingCurrentTenantEvent>();
    events.assert_dispatched::<ForgotCurrentTenantEvent>();
    Ok(())
}

#[laravel::test(app = app)]
async fn execute_runs_as_the_tenant_and_restores_the_previous_state(_app: Application) -> laravel::Result<()> {
    let tenant = make_tenant("acme").await;
    let another = make_tenant("other").await;

    let name = tenant
        .execute(|tenant| async move {
            assert!(tenant.is_current());
            Tenant::current().map(|current| current.name)
        })
        .await?;
    assert_eq!(name.as_deref(), Some("acme"));
    assert!(Tenant::current().is_none());

    another.make_current().await?;
    tenant
        .execute(|_| async { assert!(Tenant::current().is_some_and(|current| current.name == "acme")) })
        .await?;
    assert!(another.is_current());

    let callback = tenant.callback(|tenant| async move { tenant.is_current() });
    assert!(callback.await?);
    assert!(another.is_current());

    let inside = Landlord::execute(async { Tenant::check_current() }).await?;
    assert!(!inside);
    assert!(another.is_current());
    Ok(())
}

#[laravel::test(app = app)]
async fn switches_the_tenant_database(_app: Application) -> laravel::Result<()> {
    let tenant = make_tenant("acme").await;
    let another = make_tenant("other").await;

    tenant.make_current().await?;
    assert!(
        laravel::db::manager()
            .connection_names()
            .contains(&SwitchTenantDatabaseTask::connection_name(&tenant))
    );

    assert_eq!(
        tenant
            .execute(|tenant| async move { tenant_database_rows(&tenant).await })
            .await??,
        1
    );
    assert_eq!(
        tenant
            .execute(|tenant| async move { tenant_database_rows(&tenant).await })
            .await??,
        2
    );
    assert_eq!(
        another
            .execute(|tenant| async move { tenant_database_rows(&tenant).await })
            .await??,
        1
    );
    Ok(())
}

#[laravel::test(app = app_with_landlord_tenant_connection)]
async fn switching_fails_when_the_tenant_connection_is_the_landlord_connection(
    _app: Application,
) -> laravel::Result<()> {
    let tenant = make_tenant("acme").await;
    let error = tenant.make_current().await.expect_err("an invalid configuration");
    assert!(error.downcast_ref::<InvalidConfiguration>().is_some());
    assert!(!Tenant::check_current());
    Ok(())
}

#[laravel::test(app = app)]
async fn the_domain_finder_makes_the_tenant_of_the_host_current(app: Application) -> laravel::Result<()> {
    let tenant = make_tenant("acme").await;
    let events = event::fake();

    app.get("/api/current")
        .header("host", &tenant.domain)
        .await
        .assert_ok()
        .assert_see("acme");
    events.assert_not_dispatched::<TenantNotFoundForRequestEvent>();

    app.get("/api/current")
        .header("host", "unknown.test")
        .await
        .assert_ok()
        .assert_see("none");
    events.assert_dispatched_where::<TenantNotFoundForRequestEvent>(|event| event.host == "unknown.test");
    Ok(())
}

#[laravel::test(app = app)]
async fn needs_tenant_fails_without_a_current_tenant(app: Application) -> laravel::Result<()> {
    let tenant = make_tenant("acme").await;
    app.get("/api/needs-tenant")
        .header("host", "unknown.test")
        .await
        .assert_status(500);
    app.get("/api/needs-tenant")
        .header("host", &tenant.domain)
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test(app = app)]
async fn ensure_valid_tenant_session_remembers_the_tenant(app: Application) -> laravel::Result<()> {
    let tenant = make_tenant("acme").await;
    app.get("/session")
        .header("host", &tenant.domain)
        .await
        .assert_ok()
        .assert_session_has(EnsureValidTenantSession::SESSION_KEY, tenant.id);

    app.get("/session")
        .header("host", &tenant.domain)
        .with_session(json!({ EnsureValidTenantSession::SESSION_KEY: tenant.id }))
        .await
        .assert_ok();

    app.get("/session")
        .header("host", &tenant.domain)
        .with_session(json!({ EnsureValidTenantSession::SESSION_KEY: tenant.id + 1 }))
        .await
        .assert_status(401);
    Ok(())
}

static RAN_FOR: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[derive(Queueable)]
struct RecordTenant;

#[job]
impl RecordTenant {
    async fn handle(self) -> laravel::Result<()> {
        let name = Tenant::current().map_or_else(|| "none".to_owned(), |tenant| tenant.name);
        RAN_FOR.lock().unwrap().push(name);
        Ok(())
    }

    fn middleware(&self) -> impl IntoMiddleware {
        tenant_aware
    }
}

#[laravel::test(app = app)]
async fn tenant_aware_jobs_run_as_the_tenant_that_dispatched_them(_app: Application) -> laravel::Result<()> {
    let tenant = make_tenant("jobs").await;
    tenant.execute(|_| async { RecordTenant.dispatch().await }).await??;
    assert!(RAN_FOR.lock().unwrap().contains(&"jobs".to_owned()));
    assert!(Tenant::current().is_none());

    let error = RecordTenant.dispatch().await.expect_err("no tenant id");
    assert!(error.to_string().contains("No `tenantId` was set"), "{error}");
    Ok(())
}

/// Report the current tenant and the database the `tenant` connection reaches.
#[derive(clap::Parser)]
#[command(name = "tenant-noop")]
struct TenantNoop;

#[laravel::console::command]
impl TenantNoop {
    async fn handle(self, console: &mut Console) -> laravel::Result<()> {
        let tenant = Tenant::current().expect("a current tenant");
        let connection = laravel::db::connection("tenant")?;
        let file = laravel::db::query!(connection, "SELECT file FROM pragma_database_list WHERE name = 'main'")
            .scalar::<String>()
            .await?
            .unwrap_or_default();
        console.line(format!("ran for {} on {file}", tenant.name));
        Ok(())
    }
}

#[laravel::test(app = app)]
async fn tenants_artisan_runs_a_command_for_each_tenant(app: Application) -> laravel::Result<()> {
    let tenant = make_tenant("one").await;
    let another = make_tenant("two").await;

    app.command("tenants:artisan tenant-noop")
        .await
        .assert_successful()
        .assert_output_contains(&format!("ran for one on {}", tenant.database))
        .assert_output_contains(&format!("ran for two on {}", another.database))
        .assert_error_output_contains("Running command for tenant `one`");
    assert!(Tenant::current().is_none());
    Ok(())
}

#[laravel::test(app = app)]
async fn tenants_artisan_runs_a_command_for_selected_tenants(app: Application) -> laravel::Result<()> {
    let tenant = make_tenant("one").await;
    let another = make_tenant("two").await;

    app.command(&format!("tenants:artisan tenant-noop --tenant={}", another.id))
        .await
        .assert_successful()
        .assert_output_contains(&format!("ran for two on {}", another.database))
        .assert_output_missing(&format!("ran for one on {}", tenant.database));

    app.command(&format!("tenants:artisan tenant-noop --tenant={}", another.domain))
        .await
        .assert_failed()
        .assert_error_output_contains("No tenant(s) found.");
    Ok(())
}

#[laravel::test(app = app)]
async fn tenants_artisan_succeeds_without_tenants(app: Application) -> laravel::Result<()> {
    app.command("tenants:artisan tenant-noop")
        .await
        .assert_successful()
        .assert_error_output_contains("No tenants found, skipping.");
    Ok(())
}
