//! Tenant finders: `TenantFinder` and `DomainTenantFinder`, and the global middleware that runs
//! the configured finder on every request, as PHP's `Multitenancy::start()` does.

use laravel::http::{Middleware, Next, Request, Response};

use crate::events::TenantNotFoundForRequestEvent;
use crate::models::Tenant;

/// Finds the tenant of a request: PHP's `TenantFinder`. Set one with
/// [`tenant_finder`](crate::MultitenancyServiceProvider::tenant_finder).
pub trait TenantFinder: Send + Sync + 'static {
    /// The request's tenant, if any: `findForRequest()`.
    fn find_for_request(&self, request: &Request) -> impl Future<Output = laravel::Result<Option<Tenant>>> + Send;
}

/// Finds the tenant whose `domain` is the request's host: `DomainTenantFinder`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DomainTenantFinder;

impl TenantFinder for DomainTenantFinder {
    async fn find_for_request(&self, request: &Request) -> laravel::Result<Option<Tenant>> {
        let host = host(request);
        Tenant::on_landlord(Tenant::query().filter(Tenant::domain.eq(host)).first()).await
    }
}

/// The request's host, without the port: `$request->getHost()`.
pub(crate) fn host(request: &Request) -> String {
    let host = request.header("host").map_or_else(|| request.host(), str::to_owned);
    host.split(':').next().unwrap_or_default().to_lowercase()
}

/// Makes the tenant the finder finds current for the request, or dispatches
/// [`TenantNotFoundForRequestEvent`]: `Multitenancy::determineCurrentTenant()`.
pub(crate) struct DetermineCurrentTenant<F>(pub(crate) F);

impl<F: TenantFinder> Middleware for DetermineCurrentTenant<F> {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        match self.0.find_for_request(&request).await? {
            Some(tenant) => tenant.execute(|_| next.run(request)).await,
            None => {
                laravel::event::dispatch(TenantNotFoundForRequestEvent {
                    host: host(&request),
                    path: request.path().to_owned(),
                })
                .await?;
                Ok(next.run(request).await)
            }
        }
    }
}
