//! The package's events: `Spatie\Multitenancy\Events`.

use laravel::event::Event;

use crate::models::Tenant;

macro_rules! tenant_event {
    ($($(#[$doc:meta])* $name:ident),+ $(,)?) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Event)]
        pub struct $name {
            /// The tenant.
            pub tenant: Tenant,
        }
    )+};
}

tenant_event!(
    /// A tenant is about to be made current: `MakingTenantCurrentEvent`.
    MakingTenantCurrentEvent,
    /// A tenant was made current: `MadeTenantCurrentEvent`.
    MadeTenantCurrentEvent,
    /// The current tenant is about to be forgotten: `ForgettingCurrentTenantEvent`.
    ForgettingCurrentTenantEvent,
    /// The current tenant was forgotten: `ForgotCurrentTenantEvent`.
    ForgotCurrentTenantEvent,
);

/// The tenant finder found no tenant for a request: `TenantNotFoundForRequestEvent`.
#[derive(Debug, Clone, Event)]
pub struct TenantNotFoundForRequestEvent {
    /// The request's host.
    pub host: String,
    /// The request's path.
    pub path: String,
}
