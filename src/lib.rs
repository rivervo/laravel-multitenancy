//! Unopinionated multitenancy for Laravel Rust: a port of
//! [spatie/laravel-multitenancy](https://github.com/spatie/laravel-multitenancy). See the
//! [README](https://github.com/rivervo/laravel-multitenancy) for the guide.

mod commands;
mod config;
mod error;
pub mod events;
mod finder;
mod jobs;
mod middleware;
mod models;
mod provider;
mod tasks;

pub use crate::config::MultitenancyConfig;
pub use crate::error::{CurrentTenantCouldNotBeDeterminedInTenantAwareJob, InvalidConfiguration, NoCurrentTenant};
pub use crate::finder::{DomainTenantFinder, TenantFinder};
pub use crate::jobs::tenant_aware;
pub use crate::middleware::{EnsureValidTenantSession, NeedsTenant};
pub use crate::models::{Landlord, Tenant};
pub use crate::provider::MultitenancyServiceProvider;
pub use crate::tasks::{SwitchTenantDatabaseTask, SwitchTenantTask};
