//! The package's errors: `Spatie\Multitenancy\Exceptions`.

/// A request needed a current tenant but none was set: `NoCurrentTenant`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("The request expected a current tenant but none was set.")]
pub struct NoCurrentTenant;

/// The package is set up wrong: `InvalidConfiguration`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct InvalidConfiguration(pub String);

impl InvalidConfiguration {
    /// `tenantConnectionDoesNotExist()`.
    #[must_use]
    pub fn tenant_connection_does_not_exist(expected_connection_name: &str) -> Self {
        Self(format!(
            "Could not find a tenant connection named `{expected_connection_name}`. Make sure to create a \
             connection with that name in the `connections` of the `database` config."
        ))
    }

    /// `tenantConnectionIsEmptyOrEqualsToLandlordConnection()`.
    #[must_use]
    pub fn tenant_connection_is_empty_or_equals_to_landlord_connection() -> Self {
        Self(
            "`SwitchTenantDatabaseTask` fails because `tenant_database_connection_name` is `None` or equals to \
             `landlord_database_connection_name`."
                .to_owned(),
        )
    }

    /// The tenant connection isn't given as a URL, so its database can't be switched.
    #[must_use]
    pub fn tenant_connection_is_not_a_url(connection_name: &str) -> Self {
        Self(format!(
            "`SwitchTenantDatabaseTask` needs the `{connection_name}` connection to be given as a URL."
        ))
    }
}

/// A tenant-aware job couldn't find its tenant: `CurrentTenantCouldNotBeDeterminedInTenantAwareJob`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct CurrentTenantCouldNotBeDeterminedInTenantAwareJob(pub String);

impl CurrentTenantCouldNotBeDeterminedInTenantAwareJob {
    /// `noIdSet()`.
    #[must_use]
    pub fn no_id_set(job_name: &str, context_key: &str) -> Self {
        Self(format!(
            "The current tenant could not be determined in a job named `{job_name}`. No `{context_key}` was set in \
             the payload."
        ))
    }

    /// `noTenantFound()`.
    #[must_use]
    pub fn no_tenant_found(job_name: &str) -> Self {
        Self(format!(
            "The current tenant could not be determined in a job named `{job_name}`. The tenant finder could not \
             find a tenant."
        ))
    }
}
