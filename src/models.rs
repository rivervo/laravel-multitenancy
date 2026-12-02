//! `Tenant`: the PHP package's model, on the landlord connection, and `Landlord`.

use std::sync::{Arc, Mutex, PoisonError};

use laravel::context::Context;
use laravel::model::model;
use laravel::time::Timestamp;
use laravel_core::context::Internals;

use crate::config;
use crate::events::{
    ForgettingCurrentTenantEvent, ForgotCurrentTenantEvent, MadeTenantCurrentEvent, MakingTenantCurrentEvent,
};
use crate::tasks::TasksCollection;

/// A tenant: the PHP package's `Tenant` model, a row of the landlord's `tenants` table.
#[model(table = "tenants")]
pub struct Tenant {
    /// The key.
    pub id: i64,
    /// The tenant's name.
    pub name: String,
    /// The domain [`DomainTenantFinder`](crate::DomainTenantFinder) finds the tenant by.
    pub domain: String,
    /// The tenant's database, which
    /// [`SwitchTenantDatabaseTask`](crate::SwitchTenantDatabaseTask) switches the tenant
    /// connection to.
    pub database: String,
    /// `created_at`.
    pub created_at: Option<Timestamp>,
    /// `updated_at`.
    pub updated_at: Option<Timestamp>,
}

/// The current tenant of a request, job or command: the container binding PHP keeps under
/// `current_tenant_container_key`.
#[derive(Default)]
struct CurrentTenant(Mutex<Option<Tenant>>);

tokio::task_local! {
    /// The tenant `tenants:artisan` runs a command for. The command runs in a context of its own,
    /// so it can't see the caller's current tenant.
    pub(crate) static INHERITED: Tenant;
}

fn slot() -> Option<Arc<CurrentTenant>> {
    Some(Context::current()?.local::<CurrentTenant>())
}

fn set_slot(tenant: Option<Tenant>) {
    if let Some(slot) = slot() {
        *slot.0.lock().unwrap_or_else(PoisonError::into_inner) = tenant;
    }
}

impl Tenant {
    /// Runs `work` on the landlord connection, where the `tenants` table is: PHP's
    /// `UsesLandlordConnection`. Use it around the model's queries:
    ///
    /// ```ignore
    /// let tenants = Tenant::on_landlord(Tenant::query().get()).await?;
    /// ```
    pub async fn on_landlord<F: Future>(work: F) -> F::Output {
        laravel::db::using_connection(config::current().landlord_database_connection_name(), work).await
    }

    /// The tenant with key `id`, from the landlord connection.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    pub async fn find_by_key(id: i64) -> laravel::Result<Option<Self>> {
        Self::on_landlord(Self::query().filter(Self::id.eq(id)).first()).await
    }

    /// Every tenant, from the landlord connection, by key.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    pub async fn all_tenants() -> laravel::Result<Vec<Self>> {
        Self::on_landlord(Self::query().order_by(Self::id.asc()).get()).await
    }

    /// The tenant's database name: `getDatabaseName()`.
    #[must_use]
    pub fn database_name(&self) -> &str {
        &self.database
    }

    /// The current tenant of this request, job or command: `Tenant::current()`.
    #[must_use]
    pub fn current() -> Option<Self> {
        let bound = slot().and_then(|slot| slot.0.lock().unwrap_or_else(PoisonError::into_inner).clone());
        bound.or_else(|| INHERITED.try_with(Clone::clone).ok())
    }

    /// Whether a tenant is current: `checkCurrent()`.
    #[must_use]
    pub fn check_current() -> bool {
        Self::current().is_some()
    }

    /// Whether this tenant is the current one: `isCurrent()`.
    #[must_use]
    pub fn is_current(&self) -> bool {
        Self::current().is_some_and(|current| current.id == self.id)
    }

    /// Makes this tenant the current one, after forgetting the previous one: `makeCurrent()` and
    /// `MakeTenantCurrentAction`. Dispatches [`MakingTenantCurrentEvent`], runs the switch tasks,
    /// binds the tenant and puts its key in the context under `current_tenant_context_key`, then
    /// dispatches [`MadeTenantCurrentEvent`].
    ///
    /// A task's [`default_connection`](crate::SwitchTenantTask::default_connection), such as the
    /// tenant database's, applies to the code [`execute`](Self::execute) runs.
    ///
    /// # Errors
    ///
    /// Fails when a task or a listener fails.
    pub async fn make_current(&self) -> laravel::Result<()> {
        if self.is_current() {
            return Ok(());
        }

        Self::forget_current().await?;

        laravel::event::dispatch(MakingTenantCurrentEvent { tenant: self.clone() }).await?;
        TasksCollection::resolve().await?.make_current(self)?;
        self.bind_as_current_tenant();
        laravel::event::dispatch(MadeTenantCurrentEvent { tenant: self.clone() }).await
    }

    /// `BindAsCurrentTenant`.
    pub(crate) fn bind_as_current_tenant(&self) {
        let key = config::current().current_tenant_context_key;
        laravel::context::forget(&key);
        set_slot(Some(self.clone()));
        laravel::context::add(&key, self.id);
    }

    /// Forgets this tenant: `forget()` and `ForgetCurrentTenantAction`. The tenant is unbound and
    /// its key leaves the context even when a task fails; [`ForgotCurrentTenantEvent`] is only
    /// dispatched when every task succeeded.
    ///
    /// # Errors
    ///
    /// Fails when a task or a listener fails.
    pub async fn forget(&self) -> laravel::Result<()> {
        laravel::event::dispatch(ForgettingCurrentTenantEvent { tenant: self.clone() }).await?;

        let forgotten = match TasksCollection::resolve().await {
            Ok(tasks) => tasks.forget_current(),
            Err(error) => Err(error),
        };
        set_slot(None);
        laravel::context::forget(&config::current().current_tenant_context_key);
        forgotten?;

        laravel::event::dispatch(ForgotCurrentTenantEvent { tenant: self.clone() }).await
    }

    /// Forgets the current tenant, if any, and returns it: `forgetCurrent()`.
    ///
    /// # Errors
    ///
    /// As [`forget`](Self::forget).
    pub async fn forget_current() -> laravel::Result<Option<Self>> {
        let Some(tenant) = Self::current() else {
            return Ok(None);
        };
        tenant.forget().await?;
        Ok(Some(tenant))
    }

    /// Makes this tenant current, runs `work` with it, then makes the previous tenant current
    /// again, or forgets the tenant when there was none: `execute()`. Inside `work`, the switch
    /// tasks' [`default_connection`](crate::SwitchTenantTask::default_connection), such as the
    /// tenant database's, is the default connection.
    ///
    /// # Errors
    ///
    /// Fails when making a tenant current or forgetting it fails. `work`'s own result is returned
    /// as is.
    pub async fn execute<F, Fut>(&self, work: F) -> laravel::Result<Fut::Output>
    where
        F: FnOnce(Self) -> Fut,
        Fut: Future,
    {
        let original = Self::current();
        self.make_current().await?;

        let connection = TasksCollection::resolve().await?.default_connection(self);
        let output = match connection {
            Some(name) => laravel::db::using_connection(name, work(self.clone())).await,
            None => work(self.clone()).await,
        };

        match original {
            Some(original) => original.make_current().await?,
            None => {
                Self::forget_current().await?;
            }
        }
        Ok(output)
    }

    /// [`execute`](Self::execute) for later: a future that runs `work` as this tenant when
    /// awaited, such as a closure handed to a queue or scheduler: `callback()`.
    pub fn callback<F, Fut>(&self, work: F) -> impl Future<Output = laravel::Result<Fut::Output>> + use<F, Fut>
    where
        F: FnOnce(Self) -> Fut,
        Fut: Future,
    {
        let tenant = self.clone();
        async move { tenant.execute(work).await }
    }
}

/// Code that runs without a current tenant: PHP's `Landlord`.
pub struct Landlord;

impl Landlord {
    /// Forgets the current tenant, runs `work` on the landlord connection, then makes the tenant
    /// current again: `Landlord::execute()`.
    ///
    /// # Errors
    ///
    /// Fails when forgetting or restoring the tenant fails.
    pub async fn execute<F: Future>(work: F) -> laravel::Result<F::Output> {
        let original = Tenant::forget_current().await?;
        let output = Tenant::on_landlord(work).await;
        if let Some(original) = original {
            original.make_current().await?;
        }
        Ok(output)
    }
}
