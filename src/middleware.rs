//! The route middleware: `NeedsTenant` and `EnsureValidTenantSession`.

use laravel::http::{Middleware, Next, Request, Response};

use crate::error::NoCurrentTenant;
use crate::models::Tenant;

/// Fails the request with [`NoCurrentTenant`] when no tenant is current: `NeedsTenant`.
#[derive(Debug, Clone, Copy, Default)]
pub struct NeedsTenant;

impl Middleware for NeedsTenant {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if !Tenant::check_current() {
            return Err(NoCurrentTenant.into());
        }
        Ok(next.run(request).await)
    }
}

/// Remembers the current tenant in the session and answers `401` when a later request of the
/// session comes for another tenant: `EnsureValidTenantSession`. Use it on routes with a session,
/// after [`NeedsTenant`].
#[derive(Debug, Clone, Copy, Default)]
pub struct EnsureValidTenantSession;

impl EnsureValidTenantSession {
    /// The session key: `ensure_valid_tenant_session_tenant_id`.
    pub const SESSION_KEY: &'static str = "ensure_valid_tenant_session_tenant_id";
}

impl Middleware for EnsureValidTenantSession {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let tenant = Tenant::current().ok_or(NoCurrentTenant)?;
        let session = request.session()?;
        if !session.has(Self::SESSION_KEY) {
            session.put(Self::SESSION_KEY, tenant.id);
        } else if session.get::<i64>(Self::SESSION_KEY) != Some(tenant.id) {
            return Err(laravel::abort(401));
        }
        Ok(next.run(request).await)
    }
}
