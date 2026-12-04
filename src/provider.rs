//! The service provider: `MultitenancyServiceProvider`.

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::http::MiddlewareGroup;

use crate::finder::{DetermineCurrentTenant, TenantFinder};
use crate::tasks::{SwitchTenantTask, TasksCollection};

/// Registers the [`MultitenancyConfig`](crate::MultitenancyConfig) section, the landlord's
/// `tenants` migration, the switch tasks, the tenant finder and the `tenants:artisan` command:
///
/// ```ignore
/// Application::configure()
///     .with_providers(|providers| {
///         providers.add(
///             MultitenancyServiceProvider::new()
///                 .tenant_finder(DomainTenantFinder)
///                 .switch_tenant_task(SwitchTenantDatabaseTask),
///         );
///     })
/// ```
#[derive(Clone)]
pub struct MultitenancyServiceProvider {
    tenant_finder: Option<MiddlewareGroup>,
    tasks: TasksCollection,
    migrations: bool,
}

impl Default for MultitenancyServiceProvider {
    fn default() -> Self {
        Self {
            tenant_finder: None,
            tasks: TasksCollection::default(),
            migrations: true,
        }
    }
}

impl MultitenancyServiceProvider {
    /// Creates the provider, with no tenant finder and no switch tasks, as PHP's config.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Finds the current tenant of every request with `finder`, as PHP's `tenant_finder`. The
    /// request then runs as the tenant it finds.
    #[must_use]
    pub fn tenant_finder<F: TenantFinder>(mut self, finder: F) -> Self {
        self.tenant_finder = Some(MiddlewareGroup::new().with(DetermineCurrentTenant(finder)));
        self
    }

    /// Adds a task to run when a tenant becomes current or is forgotten, as an entry of PHP's
    /// `switch_tenant_tasks`. Tasks run in the order they are added.
    #[must_use]
    pub fn switch_tenant_task<T: SwitchTenantTask>(mut self, task: T) -> Self {
        self.tasks.push(task);
        self
    }

    /// Doesn't add the `tenants` migration, for applications that create the table themselves.
    #[must_use]
    pub fn without_migrations(mut self) -> Self {
        self.migrations = false;
        self
    }
}

laravel::db::migrations!(fn migrations = "database/migrations");

impl ServiceProvider for MultitenancyServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(self.tasks.clone());
        if self.migrations {
            app.migrations().add(migrations());
        }
        app.discover(env!("CARGO_CRATE_NAME"));
        if let Some(finder) = &self.tenant_finder {
            app.middleware().append(finder.clone());
        }
    }
}
