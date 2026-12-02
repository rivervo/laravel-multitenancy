//! The `tenants:artisan` command: `TenantsArtisanCommand` and the `TenantAware` command concern.

use std::ffi::OsString;

use laravel::console::{Console, command};
use laravel_console::console::{ConsoleInternals, Invoke};

use crate::config;
use crate::models::Tenant;
use crate::tasks::{SwitchTenantDatabaseTask, TasksCollection};

/// Run an Artisan command for selected tenants.
#[command("tenants:artisan")]
pub async fn tenants_artisan(
    /// The command to run, with its arguments, such as "migrate --force".
    artisan_command: String,
    /// The tenants to run the command for, matched on `tenant_artisan_search_fields`. Default:
    /// all.
    #[arg(long)]
    tenant: Vec<String>,
    /// Keep going when making a tenant current fails.
    #[arg(long)]
    continue_on_error: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let arguments: Vec<OsString> = shell_words::split(&artisan_command)
        .map_err(|error| laravel::Error::msg(format!("The command `{artisan_command}` can't be parsed: {error}")))?
        .into_iter()
        .map(OsString::from)
        .collect();

    let tenants = selected_tenants(&tenant).await?;
    if tenants.is_empty() {
        if tenant.is_empty() {
            console.warn("No tenants found, skipping.");
            return Ok(0);
        }
        console.error("No tenant(s) found.");
        return Ok(1);
    }

    let invoke = Invoke::current();
    let mut exit_code = 0u8;
    let mut command_failed = false;
    for tenant in tenants {
        let ran = tenant
            .execute(|tenant| async {
                console.line("");
                console.info(format!(
                    "Running command for tenant `{}` (id: {})...",
                    tenant.name, tenant.id
                ));
                console.line("---------------------------------------------------------");
                run_for_tenant(tenant, &invoke, arguments.clone(), console).await
            })
            .await
            .and_then(|code| code);
        let tenant_code = match ran {
            Ok(code) => {
                command_failed |= code != 0;
                0
            }
            Err(error) if continue_on_error => {
                let message = format!("Tenant (id: {}) failed: {error}", tenant.id);
                laravel::report(error);
                if let Some(current) = Tenant::current() {
                    current.forget().await?;
                }
                console.error(message);
                1
            }
            Err(error) => return Err(error),
        };
        exit_code = if continue_on_error {
            u8::from(exit_code != 0 || tenant_code != 0)
        } else {
            exit_code.saturating_add(tenant_code)
        };
    }

    Ok(if exit_code != 0 {
        exit_code
    } else {
        u8::from(command_failed)
    })
}

/// Runs the command line as the application's binary would, with the tenant current, and writes
/// its stdout, then its stderr, to the caller's stdout. The command
/// runs in a context of its own, as every command does, so `Tenant::current()` finds the tenant
/// through a task-local, and the tenant connection itself points at the tenant's database while
/// the command runs, as PHP's `SwitchTenantDatabaseTask` does.
async fn run_for_tenant(
    tenant: Tenant,
    invoke: &Invoke,
    arguments: Vec<OsString>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let switched = if TasksCollection::resolve().await?.switches_database {
        let (name, template) = SwitchTenantDatabaseTask::template()?;
        laravel::db::manager().add_connection(&name, SwitchTenantDatabaseTask::connection_config(&tenant)?);
        Some((name, template))
    } else {
        None
    };

    // The command gets a console of its own, as the scheduler gives one, and what it writes is
    // passed on, as PHP's `Artisan::call($command, [], $this->output)` writes to the caller's
    // output.
    let mut captured = Console::captured();
    let code = crate::models::INHERITED
        .scope(tenant, (invoke.0)(arguments, &mut captured))
        .await;
    let (stdout, stderr) = captured.into_output();
    for line in stdout.lines().chain(stderr.lines()) {
        console.line(line);
    }

    if let Some((name, template)) = switched {
        laravel::db::manager().add_connection(name, template);
    }
    Ok(code)
}

/// The tenants whose `tenant_artisan_search_fields` match one of `selected`, or every tenant.
async fn selected_tenants(selected: &[String]) -> laravel::Result<Vec<Tenant>> {
    let tenants = Tenant::all_tenants().await?;
    if selected.is_empty() {
        return Ok(tenants);
    }
    let fields = config::current().tenant_artisan_search_fields;
    Ok(tenants
        .into_iter()
        .filter(|tenant| {
            fields.iter().any(|field| {
                let value = match field.as_str() {
                    "id" => tenant.id.to_string(),
                    "name" => tenant.name.clone(),
                    "domain" => tenant.domain.clone(),
                    "database" => tenant.database.clone(),
                    _ => return false,
                };
                selected.contains(&value)
            })
        })
        .collect())
}
