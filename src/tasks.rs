//! Switch tasks: `SwitchTenantTask`, `TasksCollection` and `SwitchTenantDatabaseTask`.

use std::any::TypeId;
use std::sync::Arc;

use laravel::config::database::{ConnectionConfig, Database, Source};

use crate::config;
use crate::error::InvalidConfiguration;
use crate::models::Tenant;

/// Work done when a tenant becomes current or is forgotten, such as switching its database:
/// PHP's `SwitchTenantTask`. Register tasks with
/// [`switch_tenant_task`](crate::MultitenancyServiceProvider::switch_tenant_task).
pub trait SwitchTenantTask: Send + Sync + 'static {
    /// Called when `tenant` becomes current: `makeCurrent()`.
    ///
    /// # Errors
    ///
    /// A failure stops making the tenant current, after the tasks run so far forget it.
    fn make_current(&self, tenant: &Tenant) -> laravel::Result<()>;

    /// Called when the current tenant is forgotten: `forgetCurrent()`.
    ///
    /// # Errors
    ///
    /// A failure is returned after every task ran.
    fn forget_current(&self) -> laravel::Result<()>;

    /// The connection that is the default while code runs as `tenant` in
    /// [`Tenant::execute`], the tenant finder, tenant-aware jobs and `tenants:artisan`. `None`,
    /// the default, leaves the default connection alone.
    fn default_connection(&self, _tenant: &Tenant) -> Option<String> {
        None
    }
}

/// The registered tasks: PHP's `TasksCollection`.
#[derive(Clone, Default)]
pub(crate) struct TasksCollection {
    pub(crate) tasks: Vec<Arc<dyn SwitchTenantTask>>,
    pub(crate) switches_database: bool,
}

impl TasksCollection {
    pub(crate) fn push<T: SwitchTenantTask>(&mut self, task: T) {
        self.switches_database |= TypeId::of::<T>() == TypeId::of::<SwitchTenantDatabaseTask>();
        self.tasks.push(Arc::new(task));
    }

    pub(crate) async fn resolve() -> laravel::Result<laravel::container::Inject<Self>> {
        laravel::resolve::<Self>().await
    }

    pub(crate) fn make_current(&self, tenant: &Tenant) -> laravel::Result<()> {
        for (index, task) in self.tasks.iter().enumerate() {
            if let Err(error) = task.make_current(tenant) {
                let _ = Self::forget_current_using(self.tasks[..=index].iter().rev());
                return Err(error);
            }
        }
        Ok(())
    }

    pub(crate) fn forget_current(&self) -> laravel::Result<()> {
        Self::forget_current_using(self.tasks.iter())
    }

    fn forget_current_using<'a>(tasks: impl Iterator<Item = &'a Arc<dyn SwitchTenantTask>>) -> laravel::Result<()> {
        let mut first = None;
        for task in tasks {
            if let Err(error) = task.forget_current() {
                first.get_or_insert(error);
            }
        }
        first.map_or(Ok(()), Err)
    }

    pub(crate) fn default_connection(&self, tenant: &Tenant) -> Option<String> {
        self.tasks.iter().rev().find_map(|task| task.default_connection(tenant))
    }
}

/// Switches the tenant connection's database to the current tenant's `database`:
/// `SwitchTenantDatabaseTask`.
///
/// PHP changes the `tenant` connection itself, which one PHP process can do because it serves one
/// request at a time. A Laravel Rust server handles many requests at once, so each tenant gets a
/// connection of its own, named [`connection_name`](Self::connection_name), made from the tenant
/// connection with the database replaced. When the tenant connection is the default connection,
/// that connection is the default while code runs as the tenant.
#[derive(Debug, Clone, Copy, Default)]
pub struct SwitchTenantDatabaseTask;

impl SwitchTenantDatabaseTask {
    /// The name of `tenant`'s connection: the tenant connection's name, an underscore and the
    /// tenant's key, such as `tenant_1`.
    #[must_use]
    pub fn connection_name(tenant: &Tenant) -> String {
        format!("{}_{}", config::current().tenant_database_connection_name(), tenant.id)
    }

    /// The tenant connection's settings with the database set to `tenant`'s.
    ///
    /// # Errors
    ///
    /// Fails when the tenant connection is the landlord connection, isn't defined or isn't given
    /// as a URL.
    pub fn connection_config(tenant: &Tenant) -> laravel::Result<ConnectionConfig> {
        let (_, mut template) = Self::template()?;
        let Source::Url(url) = &template.source else {
            return Err(InvalidConfiguration::tenant_connection_is_not_a_url(
                &config::current().tenant_database_connection_name(),
            )
            .into());
        };
        template.source = Source::Url(with_database(url, tenant.database_name()));
        Ok(template)
    }

    /// The tenant connection's name and settings, as configured.
    pub(crate) fn template() -> laravel::Result<(String, ConnectionConfig)> {
        let config = config::current();
        let name = config.tenant_database_connection_name();
        if name == config.landlord_database_connection_name() {
            return Err(InvalidConfiguration::tenant_connection_is_empty_or_equals_to_landlord_connection().into());
        }
        let template = laravel::config()
            .get::<Database>()
            .and_then(|database| database.connections.get(&name).cloned())
            .ok_or_else(|| InvalidConfiguration::tenant_connection_does_not_exist(&name))?;
        Ok((name, template))
    }

    /// Registers `tenant`'s connection, or registers it again when its settings changed, and
    /// returns its name.
    ///
    /// # Errors
    ///
    /// As [`connection_config`](Self::connection_config).
    pub fn register_connection(tenant: &Tenant) -> laravel::Result<String> {
        let name = Self::connection_name(tenant);
        let config = Self::connection_config(tenant)?;
        let manager = laravel::db::manager();
        let registered = manager
            .configuration(&name)
            .ok()
            .and_then(|current| match current.source {
                Source::Url(url) => Some(url),
                #[allow(unreachable_patterns)]
                _ => None,
            });
        let wanted = match &config.source {
            Source::Url(url) => Some(url),
            #[allow(unreachable_patterns)]
            _ => None,
        };
        if registered.as_ref() != wanted {
            manager.add_connection(&name, config);
        }
        Ok(name)
    }
}

impl SwitchTenantTask for SwitchTenantDatabaseTask {
    fn make_current(&self, tenant: &Tenant) -> laravel::Result<()> {
        Self::register_connection(tenant).map(|_| ())
    }

    fn forget_current(&self) -> laravel::Result<()> {
        Self::template().map(|_| ())
    }

    fn default_connection(&self, tenant: &Tenant) -> Option<String> {
        (config::current().tenant_database_connection_name() == config::default_connection_name())
            .then(|| Self::connection_name(tenant))
    }
}

/// The URL with its database replaced by `database`: the path for SQLite, the first path segment
/// otherwise. The query string stays.
fn with_database(url: &str, database: &str) -> String {
    let (base, query) = url
        .split_once('?')
        .map_or((url, None), |(base, query)| (base, Some(query)));
    let mut rewritten = if base.starts_with("sqlite:") {
        format!("sqlite://{database}")
    } else {
        let scheme_end = base.find("://").map_or(0, |index| index + 3);
        let path_start = base[scheme_end..]
            .find('/')
            .map_or(base.len(), |index| scheme_end + index);
        format!("{}/{database}", &base[..path_start])
    };
    if let Some(query) = query {
        rewritten.push('?');
        rewritten.push_str(query);
    }
    rewritten
}

#[cfg(test)]
mod tests {
    use super::with_database;

    #[test]
    fn replaces_the_database_of_urls() {
        assert_eq!(
            with_database("mysql://root:secret@localhost:3306/landlord", "tenant_1"),
            "mysql://root:secret@localhost:3306/tenant_1"
        );
        assert_eq!(
            with_database("postgres://localhost/app?sslmode=disable", "tenant_1"),
            "postgres://localhost/tenant_1?sslmode=disable"
        );
        assert_eq!(with_database("postgres://localhost", "t"), "postgres://localhost/t");
        assert_eq!(
            with_database("sqlite://database/tenant.sqlite?mode=rwc", "/tmp/t1.sqlite"),
            "sqlite:///tmp/t1.sqlite?mode=rwc"
        );
    }
}
