//! The package's settings: `config/multitenancy.php`.

use laravel::config::Section;
use laravel::config::database::Database;

/// The package's settings: `config/multitenancy.php`.
///
/// `tenant_finder` and `switch_tenant_tasks` name PHP classes, so they are set on
/// [`MultitenancyServiceProvider`](crate::MultitenancyServiceProvider) instead.
#[derive(Debug, Clone, Section)]
pub struct MultitenancyConfig {
    /// The columns `tenants:artisan --tenant` matches: `tenant_artisan_search_fields`. Any of
    /// `id`, `name`, `domain` and `database`.
    #[section(default = vec!["id".to_owned()])]
    pub tenant_artisan_search_fields: Vec<String>,

    /// The connection that reaches the tenant database: `tenant_database_connection_name`.
    /// `None` uses the default connection.
    pub tenant_database_connection_name: Option<String>,

    /// The connection that reaches the landlord database, which holds the `tenants` table:
    /// `landlord_database_connection_name`. `None` uses the default connection.
    pub landlord_database_connection_name: Option<String>,

    /// The context key that holds the current tenant's id, which queued jobs inherit:
    /// `current_tenant_context_key`.
    #[section(default = "tenantId".to_owned())]
    pub current_tenant_context_key: String,
}

impl MultitenancyConfig {
    /// The tenant connection's name: `tenantDatabaseConnectionName()`.
    #[must_use]
    pub fn tenant_database_connection_name(&self) -> String {
        self.tenant_database_connection_name
            .clone()
            .unwrap_or_else(default_connection_name)
    }

    /// The landlord connection's name: `landlordDatabaseConnectionName()`.
    #[must_use]
    pub fn landlord_database_connection_name(&self) -> String {
        self.landlord_database_connection_name
            .clone()
            .unwrap_or_else(default_connection_name)
    }
}

/// `config('database.default')`: the configured default, not the one a tenant scope sets.
pub(crate) fn default_connection_name() -> String {
    laravel::config()
        .get::<Database>()
        .map(|database| database.default.clone())
        .unwrap_or_default()
}

/// The application's settings, or the defaults outside an application.
pub(crate) fn current() -> MultitenancyConfig {
    if laravel::context::Context::current().is_none() {
        return MultitenancyConfig::default();
    }

    laravel::config()
        .get::<MultitenancyConfig>()
        .cloned()
        .unwrap_or_default()
}
