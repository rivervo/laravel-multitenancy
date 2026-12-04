# Multitenancy for Laravel Rust

`laravel-multitenancy` is a port of [spatie/laravel-multitenancy](https://github.com/spatie/laravel-multitenancy) to [Laravel Rust](https://crates.io/crates/laravel-rust). It makes an application tenant aware with only the bare essentials: it determines the current tenant of a request, and runs the tasks you choose when the current tenant changes, such as switching to the tenant's database. It works with one database or a database per tenant.

> [!NOTE]
> This is a community port maintained by [Rivervo](https://github.com/rivervo). It is not an official package of Spatie. It follows spatie/laravel-multitenancy **4.3.2**: the same landlord `tenants` table, the `Tenant` model's `make_current` / `forget_current` / `current` / `check_current` / `execute` / `callback`, tenant finders, switch tasks, the `NeedsTenant` and `EnsureValidTenantSession` middleware, tenant-aware jobs, `tenants:artisan` and the four events, with Rust naming. All credit for the design goes to Spatie and the package's contributors.

- [How it differs from laravel-tenancy](#how-it-differs-from-laravel-tenancy)
- [Installation](#installation)
- [Tenants](#tenants)
- [Finding the current tenant](#finding-the-current-tenant)
- [Working with the current tenant](#working-with-the-current-tenant)
- [Switch tasks](#switch-tasks)
- [Middleware](#middleware)
- [Queued jobs](#queued-jobs)
- [Running commands for tenants](#running-commands-for-tenants)
- [Events](#events)
- [Settings](#settings)
- [Testing](#testing)
- [Differences from PHP](#differences-from-php)
- [Not yet ported (planned for a later release)](#not-yet-ported-planned-for-a-later-release)
- [License](#license)

## How it differs from laravel-tenancy

Rivervo also maintains [`laravel-tenancy`](https://github.com/rivervo/laravel-tenancy), a port of stancl/tenancy. The two solve the same problem with different philosophies, as their PHP originals do:

- **laravel-multitenancy** (this crate, Spatie) is the lighter, unopinionated one. It gives you a `tenants` table with a name, a domain and a database, a way to find the current tenant, and switch tasks; you create tenant databases, run their migrations and decide what else changes per tenant yourself.
- **laravel-tenancy** (stancl) is the batteries-included one: it creates, migrates and deletes tenant databases for you, stores custom attributes in a `data` column, keeps tenant domains in their own table and ships identification middleware for domains, subdomains, paths and request data.

## Installation

```shell
cargo add laravel-multitenancy
```

Register the service provider in `src/app.rs`. With no tenant finder and no tasks, as in PHP's default config, nothing happens automatically; add what you need:

```rust
use laravel_multitenancy::{DomainTenantFinder, MultitenancyServiceProvider, SwitchTenantDatabaseTask};

Application::configure()
    .with_providers(|providers| {
        providers.add(
            MultitenancyServiceProvider::new()
                .tenant_finder(DomainTenantFinder)
                .switch_tenant_task(SwitchTenantDatabaseTask),
        );
    })
```

The provider adds the landlord's `tenants` migration (`id`, `name`, `domain`, `database`, timestamps), the same table as PHP's `create_landlord_tenants_table` stub. Run `laravel migrate`. Migrations run on the default connection, or the one `--database` names; call `.without_migrations()` to create the table yourself.

For a database per tenant, define a `tenant` connection next to your landlord connection, and point the package at both, in `src/config/database.rs` and `src/app.rs`:

```rust
database.add_connection("tenant", ConnectionConfig::new(env.get("TENANT_DATABASE_URL")?));

.with_config(|config, _| {
    let multitenancy = config.section_mut::<MultitenancyConfig>();
    multitenancy.tenant_database_connection_name = Some("tenant".to_owned());
    multitenancy.landlord_database_connection_name = Some("landlord".to_owned());
})
```

## Tenants

`Tenant` is the PHP package's model. Its queries run on the landlord connection when you wrap them in `Tenant::on_landlord`, PHP's `UsesLandlordConnection`:

```rust
use laravel_multitenancy::Tenant;

let tenant = Tenant::on_landlord(create!(Tenant {
    name: "Acme".to_owned(),
    domain: "acme.example.com".to_owned(),
    database: "acme".to_owned(),
}))
.await?;

let tenant = Tenant::find_by_key(1).await?;
let tenants = Tenant::all_tenants().await?;
```

## Finding the current tenant

The tenant finder runs on every request, as PHP's `tenant_finder` does, and the request runs as the tenant it finds. When it finds none, it dispatches `TenantNotFoundForRequestEvent` and the request goes on without a tenant.

`DomainTenantFinder` finds the tenant whose `domain` is the request's host. To find tenants another way, implement `TenantFinder`:

```rust
use laravel::http::Request;
use laravel_multitenancy::{Tenant, TenantFinder};

struct HeaderTenantFinder;

impl TenantFinder for HeaderTenantFinder {
    async fn find_for_request(&self, request: &Request) -> laravel::Result<Option<Tenant>> {
        let Some(id) = request.header("X-Tenant").and_then(|id| id.parse().ok()) else {
            return Ok(None);
        };
        Tenant::find_by_key(id).await
    }
}
```

## Working with the current tenant

```rust
tenant.make_current().await?;          // makeCurrent()
Tenant::current();                     // Option<Tenant>
Tenant::check_current();               // bool
tenant.is_current();                   // bool
Tenant::forget_current().await?;       // Option<Tenant>, the forgotten one

// Run code as a tenant, then go back to the previous tenant, or to none.
let count = tenant
    .execute(|tenant| async move { Post::query().count().await })
    .await??;

// The same, for later.
let later = tenant.callback(|tenant| async move { /* ... */ });

// Run code without a current tenant, on the landlord connection.
let tenants = Landlord::execute(async { Tenant::query().get().await }).await??;
```

The current tenant belongs to the request, job or command that made it current; other requests running at the same time have their own. Its key is in the [context](https://github.com/laravel/rust-framework/blob/0.x/docs/context.md) under `current_tenant_context_key` (`tenantId`), so log lines carry it and queued jobs inherit it.

## Switch tasks

A switch task runs when a tenant becomes current and when it's forgotten, as PHP's `switch_tenant_tasks`. Add tasks to the provider with `switch_tenant_task`; they run in that order. When a task fails while making a tenant current, the tasks run so far forget it again.

### Switching databases

`SwitchTenantDatabaseTask` points the tenant connection at the current tenant's `database`. It fails with `InvalidConfiguration` when the tenant connection is the landlord connection or isn't defined.

Inside `Tenant::execute`, requests the tenant finder found a tenant for, tenant-aware jobs and `tenants:artisan`, the tenant's database is the default connection when the tenant connection is the default connection. Otherwise, reach the tenant's database through its connection:

```rust
let name = SwitchTenantDatabaseTask::connection_name(&tenant); // such as `tenant_1`
let posts = laravel::db::connection(&name)?.table("posts").count().await?;
```

### Your own tasks

```rust
use laravel_multitenancy::{SwitchTenantTask, Tenant};

struct SetTenantLocale;

impl SwitchTenantTask for SetTenantLocale {
    fn make_current(&self, tenant: &Tenant) -> laravel::Result<()> {
        // ...
        Ok(())
    }

    fn forget_current(&self) -> laravel::Result<()> {
        Ok(())
    }
}
```

A task may also return a connection from `default_connection`, which is then the default connection while code runs as the tenant.

## Middleware

```rust
use laravel_multitenancy::{EnsureValidTenantSession, NeedsTenant};

routing.web(|route| {
    route
        .middleware((NeedsTenant, EnsureValidTenantSession))
        .group(|route| {
            route.get("/dashboard", dashboard::show);
        });
});
```

`NeedsTenant` fails the request with `NoCurrentTenant` when no tenant is current. `EnsureValidTenantSession` stores the current tenant's key in the session under `ensure_valid_tenant_session_tenant_id` and answers `401` when the session is later used for another tenant.

## Queued jobs

A job dispatched while a tenant is current carries the tenant's key in its context. Add the `tenant_aware` job middleware, PHP's `TenantAware` interface, to run the job as that tenant:

```rust
use laravel::queue::{IntoMiddleware, job};

#[job]
impl SendInvoice {
    async fn handle(self) -> laravel::Result<()> {
        // Tenant::current() is the tenant that dispatched the job...
        Ok(())
    }

    fn middleware(&self) -> impl IntoMiddleware {
        laravel_multitenancy::tenant_aware
    }
}
```

When the job carries no key, or no tenant has it, the job is deleted and fails with `CurrentTenantCouldNotBeDeterminedInTenantAwareJob`. Jobs without the middleware run without a current tenant.

## Running commands for tenants

`tenants:artisan` runs a command for every tenant, or the ones `--tenant` selects, matched on `tenant_artisan_search_fields` (`id` by default; also `name`, `domain` and `database`):

```shell
laravel tenants:artisan "migrate --database=tenant --force"
laravel tenants:artisan "reports:send" --tenant=1 --tenant=3
```

While the command runs for a tenant, the tenant is current and the tenant connection points at the tenant's database. Without tenants, it warns `No tenants found, skipping.` and succeeds, so a first deploy isn't aborted; when `--tenant` matches none, it fails. It exits with a failure when the command failed for any tenant.

## Events

All in `laravel_multitenancy::events`, each with the `tenant`:

| Event | When |
| --- | --- |
| `MakingTenantCurrentEvent` | before a tenant becomes current |
| `MadeTenantCurrentEvent` | after a tenant became current |
| `ForgettingCurrentTenantEvent` | before the current tenant is forgotten |
| `ForgotCurrentTenantEvent` | after it was forgotten, when every task succeeded |
| `TenantNotFoundForRequestEvent` | the tenant finder found no tenant (with the request's `host` and `path`) |

## Settings

`MultitenancyConfig`, set in `with_config`:

| Field | PHP key | Default |
| --- | --- | --- |
| `tenant_database_connection_name` | `tenant_database_connection_name` | `None`: the default connection |
| `landlord_database_connection_name` | `landlord_database_connection_name` | `None`: the default connection |
| `current_tenant_context_key` | `current_tenant_context_key` | `tenantId` |
| `tenant_artisan_search_fields` | `tenant_artisan_search_fields` | `["id"]` |

PHP's `tenant_finder` and `switch_tenant_tasks` name classes, so they are the provider's `tenant_finder` and `switch_tenant_task` methods.

## Testing

```shell
cargo test
```

The tests run on SQLite and port the PHP package's tenant, database switching, domain finder, middleware, tenant-aware job and `tenants:artisan` tests where they map.

## Differences from PHP

- **Concurrent requests.** A PHP process serves one request at a time, so PHP binds the current tenant in the container and changes the `tenant` connection's database in place. A Laravel Rust server handles many requests at once, so the current tenant belongs to the request, job or command, and `SwitchTenantDatabaseTask` gives each tenant a connection of its own (`tenant_1`, ...) made from the tenant connection. Only `tenants:artisan`, which runs one tenant after another in a console process, points the `tenant` connection itself at each tenant's database, as PHP does.
- **The default connection is scoped.** Laravel Rust switches the default connection for a block of code, not from a point on. So the tenant's database is the default connection inside `execute`, finder requests, tenant-aware jobs and `tenants:artisan`; after a bare `make_current()` the tenant is current and its connection is registered, but the default connection doesn't change.
- **Tenant-aware jobs opt in** with the `tenant_aware` job middleware, as PHP's `TenantAware` interface. Laravel Rust has no hook that runs around every job, so `queues_are_tenant_aware_by_default` can't be honoured: jobs without the middleware are not tenant aware, as with PHP's `NotTenantAware`.
- **`tenants:artisan`** runs the command in a context of its own, as every Laravel Rust command does; the tenant is passed to it. A failing command is a non-zero exit code for that tenant and the run goes on, so `--continue-on-error` only changes what happens when making a tenant current fails. The command line is required, not asked for. The command's output, stdout then stderr, is written to `tenants:artisan`'s stdout once the command finishes for a tenant, as PHP's `Artisan::call` writes it to the caller's output.
- `Landlord::execute` also runs its code on the landlord connection, since the tenant's default connection stays in effect for the enclosing block.
- `TenantNotFoundForRequestEvent` carries the request's host and path instead of the request.
- `current_tenant_container_key` has no counterpart: Laravel Rust's container isn't keyed by strings.

## Not yet ported (planned for a later release)

- `PrefixCacheTask`: Laravel Rust's cache prefix is set once per application and can't be changed per request yet; this needs support in the framework.
- `SwitchRouteCacheTask` and `shared_routes_cache`: Laravel Rust has no route cache files.
- `tenant_model` (your own tenant model, PHP's `IsTenant`), the `actions` overrides, and `TenantCollection` (`eachCurrent`, `mapCurrent`).
- `queueable_to_job`, `tenant_aware_jobs` / `not_tenant_aware_jobs` lists and tenant-aware queued closures, listeners, mailables, notifications and broadcasts; retrying tenant-aware jobs (`queue:retry`).
- The `TenantAware` concern for your own commands (`--tenant` on any command), `MigrateTenantAction` and `UsesTenantConnection` / `UsesMultitenancyConfig`.
- The Octane integration.

## License

The MIT License (MIT). Copyright (c) Spatie bvba and Rivervo. See [LICENSE.md](LICENSE.md).
