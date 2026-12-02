//! `create_landlord_tenants_table`: the landlord's `tenants` table.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tenants", |table| {
            table.id();
            table.string("name");
            table.string("domain").unique();
            table.string("database").unique();
            table.timestamps();
        })
        .await
}
