//! Tenant-aware queued jobs: PHP's `TenantAware` jobs and `MakeQueueTenantAwareAction`.

use laravel::queue::{Attempt, Next, middleware};

use crate::config;
use crate::error::CurrentTenantCouldNotBeDeterminedInTenantAwareJob;
use crate::models::Tenant;

/// Job middleware that runs the job as the tenant that was current when it was dispatched:
/// PHP's `TenantAware` interface. A job dispatched as a tenant carries the tenant's key in its
/// context, under `current_tenant_context_key`. When the key is missing or no tenant has it, the
/// job is deleted and fails with [`CurrentTenantCouldNotBeDeterminedInTenantAwareJob`].
///
/// ```ignore
/// #[job]
/// impl SendInvoice {
///     fn middleware(&self) -> impl IntoMiddleware {
///         laravel_multitenancy::tenant_aware
///     }
/// }
/// ```
#[middleware]
pub async fn tenant_aware(attempt: &Attempt, next: Next) -> laravel::Result<()> {
    let key = config::current().current_tenant_context_key;
    let id = laravel::context::get::<serde_json::Value>(&key).and_then(|value| match value {
        serde_json::Value::Number(number) => number.as_i64(),
        serde_json::Value::String(string) => string.parse().ok(),
        _ => None,
    });
    let Some(id) = id else {
        attempt.delete();
        return Err(CurrentTenantCouldNotBeDeterminedInTenantAwareJob::no_id_set(attempt.name(), &key).into());
    };
    let Some(tenant) = Tenant::find_by_key(id).await? else {
        attempt.delete();
        return Err(CurrentTenantCouldNotBeDeterminedInTenantAwareJob::no_tenant_found(attempt.name()).into());
    };
    tenant.execute(|_| next.run()).await?
}
