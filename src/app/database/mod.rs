use super::*;

const MIGRATIONS: &[&str] = &[
    include_str!("../../../migrations/0001_initial_schema.sql"),
    include_str!("../../../migrations/0002_student_location_upsert.sql"),
    include_str!("../../../migrations/0003_student_location_bus.sql"),
    include_str!("../../../migrations/0004_bus_driver_name.sql"),
    include_str!("../../../migrations/0005_seed_default_buses.sql"),
    include_str!("../../../migrations/0006_boarding_confirmations.sql"),
];

pub(super) async fn migrate(pool: &PgPool) -> Result<(), sqlx::Error> {
    let mut transaction = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1, $2)")
        .bind(0x425553_i32)
        .bind(1_i32)
        .execute(&mut *transaction)
        .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS app_schema_migrations (version TEXT PRIMARY KEY, applied_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP)",
    )
    .execute(&mut *transaction)
    .await?;
    for (index, migration) in MIGRATIONS.iter().enumerate() {
        let version = format!("{:04}", index + 1);
        let applied = sqlx::query("SELECT 1 FROM app_schema_migrations WHERE version=$1")
            .bind(&version)
            .fetch_optional(&mut *transaction)
            .await?;
        if applied.is_none() {
            sqlx::raw_sql(migration).execute(&mut *transaction).await?;
            sqlx::query("INSERT INTO app_schema_migrations(version) VALUES($1)")
                .bind(version)
                .execute(&mut *transaction)
                .await?;
        }
    }
    transaction.commit().await
}
