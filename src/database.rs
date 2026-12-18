use anyhow::{Result, anyhow};
use db_common::database::postgres_options;
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, DbErr,
    Statement, TransactionTrait, Value,
};
use tracing::info;

pub async fn connect() -> Result<DatabaseConnection, DbErr> {
    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:postgres@localhost:5432/pharma".to_string());
    connect_with_url(&database_url).await
}

pub async fn connect_with_url(database_url: &str) -> Result<DatabaseConnection, DbErr> {
    connect_with_options(postgres_options(database_url)).await
}

/// Test-only connection that enables SQLx statement logging, so integration
/// tests can count the queries a request executes.
#[doc(hidden)]
pub async fn connect_with_url_logging(database_url: &str) -> Result<DatabaseConnection, DbErr> {
    let mut options = postgres_options(database_url);
    options.sqlx_logging(true);
    options.sqlx_logging_level(log::LevelFilter::Info);
    connect_with_options(options).await
}

/// Test-only connection that provisions an isolated PostgreSQL schema per test
/// against `TEST_DATABASE_URL` (or `postgres://postgres:postgres@localhost:5432/pharma`).
#[doc(hidden)]
pub async fn connect_test_db(logging: bool) -> Result<DatabaseConnection, DbErr> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(1);

    let base_url = std::env::var("TEST_DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:postgres@localhost:5432/pharma".to_string());
    let schema = format!(
        "test_{}_{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );

    let admin = Database::connect(postgres_options(&base_url)).await?;
    admin
        .execute_raw(Statement::from_string(
            DatabaseBackend::Postgres,
            format!("DROP SCHEMA IF EXISTS {schema} CASCADE"),
        ))
        .await?;
    admin
        .execute_raw(Statement::from_string(
            DatabaseBackend::Postgres,
            format!("CREATE SCHEMA {schema}"),
        ))
        .await?;
    admin.close().await?;

    let mut options = postgres_options(&base_url);
    options.set_schema_search_path(format!("{schema}, public"));
    if logging {
        options.sqlx_logging(true);
        options.sqlx_logging_level(log::LevelFilter::Info);
    }
    connect_with_options(options).await
}

async fn connect_with_options(options: ConnectOptions) -> Result<DatabaseConnection, DbErr> {
    let db = Database::connect(options).await?;

    init_schema_and_seed(&db)
        .await
        .map_err(|e| DbErr::Custom(e.to_string()))?;

    Ok(db)
}

/// Schema migrations, applied in order and recorded in `schema_migrations`.
/// Each entry is a list of complete statements: they are never split on `;`,
/// so a comment or a function body containing one cannot break them.
const MIGRATIONS: &[&[&str]] = &[
    &[
        r#"CREATE EXTENSION IF NOT EXISTS unaccent SCHEMA public"#,
        r#"CREATE OR REPLACE FUNCTION immutable_unaccent(text)
        RETURNS text AS $$
            SELECT public.unaccent('public.unaccent'::regdictionary, $1);
        $$ LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT"#,
        r#"CREATE TABLE IF NOT EXISTS categories (
            id BIGSERIAL PRIMARY KEY,
            slug TEXT NOT NULL UNIQUE
        )"#,
        r#"CREATE TABLE IF NOT EXISTS category_locales (
            id BIGSERIAL PRIMARY KEY,
            category_id BIGINT NOT NULL REFERENCES categories(id) ON DELETE CASCADE,
            locale TEXT NOT NULL,
            name TEXT NOT NULL,
            UNIQUE(category_id, locale)
        )"#,
        r#"CREATE TABLE IF NOT EXISTS compounds (
            id BIGSERIAL PRIMARY KEY,
            category_id BIGINT NOT NULL REFERENCES categories(id) ON DELETE RESTRICT,
            slug TEXT NOT NULL UNIQUE,
            display_unit TEXT,
            display_unit_ratio DOUBLE PRECISION
        )"#,
        r#"CREATE TABLE IF NOT EXISTS compound_locales (
            id BIGSERIAL PRIMARY KEY,
            compound_id BIGINT NOT NULL REFERENCES compounds(id) ON DELETE CASCADE,
            locale TEXT NOT NULL,
            name TEXT NOT NULL,
            UNIQUE(compound_id, locale)
        )"#,
        r#"CREATE TABLE IF NOT EXISTS compound_aliases (
            id BIGSERIAL PRIMARY KEY,
            compound_id BIGINT NOT NULL REFERENCES compounds(id) ON DELETE CASCADE,
            alias TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS models (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            description TEXT NOT NULL,
            parameters TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS formulations (
            id BIGSERIAL PRIMARY KEY,
            compound_id BIGINT NOT NULL REFERENCES compounds(id) ON DELETE CASCADE,
            name TEXT,
            half_life_days DOUBLE PRECISION,
            c_max DOUBLE PRECISION,
            tmax DOUBLE PRECISION,
            bioavailability DOUBLE PRECISION,
            model_name TEXT,
            model_version TEXT,
            multiplier_used TEXT,
            data_quality TEXT NOT NULL DEFAULT 'unverified',
            notes TEXT
        )"#,
        r#"CREATE TABLE IF NOT EXISTS formulation_locales (
            id BIGSERIAL PRIMARY KEY,
            formulation_id BIGINT NOT NULL REFERENCES formulations(id) ON DELETE CASCADE,
            locale TEXT NOT NULL,
            name TEXT NOT NULL,
            UNIQUE(formulation_id, locale)
        )"#,
        r#"CREATE TABLE IF NOT EXISTS sources (
            id BIGSERIAL PRIMARY KEY,
            url TEXT UNIQUE,
            title TEXT NOT NULL,
            notes TEXT,
            source_type TEXT NOT NULL DEFAULT 'scientific_study'
        )"#,
        r#"CREATE TABLE IF NOT EXISTS formulation_sources (
            formulation_id BIGINT NOT NULL REFERENCES formulations(id) ON DELETE CASCADE,
            source_id BIGINT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
            notes TEXT,
            PRIMARY KEY (formulation_id, source_id)
        )"#,
        r#"CREATE INDEX IF NOT EXISTS idx_compounds_category ON compounds(category_id)"#,
        r#"CREATE INDEX IF NOT EXISTS idx_compounds_slug ON compounds(slug)"#,
        r#"CREATE INDEX IF NOT EXISTS idx_formulations_compound ON formulations(compound_id)"#,
        r#"CREATE INDEX IF NOT EXISTS idx_formulations_half_life ON formulations(half_life_days)"#,
        r#"CREATE INDEX IF NOT EXISTS idx_category_locales ON category_locales(locale, category_id)"#,
        r#"CREATE INDEX IF NOT EXISTS idx_compound_locales ON compound_locales(locale, compound_id)"#,
        r#"CREATE INDEX IF NOT EXISTS idx_formulation_locales ON formulation_locales(locale, formulation_id)"#,
        r#"CREATE INDEX IF NOT EXISTS idx_compound_locales_fts
        ON compound_locales USING GIN (to_tsvector('simple', immutable_unaccent(name)))"#,
        r#"CREATE INDEX IF NOT EXISTS idx_compound_aliases_fts
        ON compound_aliases USING GIN (to_tsvector('simple', immutable_unaccent(alias)))"#,
        r#"CREATE INDEX IF NOT EXISTS idx_formulation_locales_fts
        ON formulation_locales USING GIN (to_tsvector('simple', immutable_unaccent(name)))"#,
        r#"CREATE INDEX IF NOT EXISTS idx_sources_fts
        ON sources USING GIN (to_tsvector('simple', immutable_unaccent(title || ' ' || COALESCE(notes, ''))))"#,
    ],
    &[
        // `cmax` is a reserved system column name in PostgreSQL, so the column is
        // `c_max`. Rename it on databases that applied the original schema.
        r#"DO $$
        BEGIN
            IF EXISTS (
                SELECT 1 FROM information_schema.columns
                WHERE table_schema = current_schema()
                  AND table_name = 'formulations'
                  AND column_name = 'cmax'
            ) THEN
                ALTER TABLE formulations RENAME COLUMN cmax TO c_max;
            END IF;
        END $$"#,
    ],
];

async fn migrate(db: &DatabaseConnection) -> Result<()> {
    db.execute_raw(Statement::from_string(
        DatabaseBackend::Postgres,
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version BIGINT PRIMARY KEY,
            applied_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )"
        .to_owned(),
    ))
    .await?;

    let applied: i64 = db
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Postgres,
            "SELECT COALESCE(MAX(version), 0) AS version FROM schema_migrations".to_owned(),
        ))
        .await?
        .map(|row| row.try_get("", "version"))
        .transpose()?
        .unwrap_or(0);

    for (index, statements) in MIGRATIONS.iter().enumerate() {
        let version = (index + 1) as i64;
        if version <= applied {
            continue;
        }

        let tx = db.begin().await?;
        // `CREATE EXTENSION` is database-wide and not safe to run concurrently,
        // so serialize migrations across processes and test schemas.
        tx.query_one_raw(Statement::from_string(
            DatabaseBackend::Postgres,
            "SELECT pg_advisory_xact_lock(hashtext('pharma-db-migrations'))".to_owned(),
        ))
        .await?;
        for statement in *statements {
            tx.execute_raw(Statement::from_string(
                DatabaseBackend::Postgres,
                (*statement).to_owned(),
            ))
            .await?;
        }
        tx.execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO schema_migrations (version) VALUES ($1)",
            [version.into()],
        ))
        .await?;
        tx.commit().await?;

        info!(version, "applied schema migration");
    }

    Ok(())
}

async fn init_schema_and_seed(db: &DatabaseConnection) -> Result<()> {
    migrate(db).await?;

    for (table, column, definition) in [
        ("compounds", "display_unit", "TEXT"),
        ("compounds", "display_unit_ratio", "DOUBLE PRECISION"),
    ] {
        db.execute_raw(Statement::from_string(
            DatabaseBackend::Postgres,
            format!("ALTER TABLE {table} ADD COLUMN IF NOT EXISTS {column} {definition}"),
        ))
        .await?;
    }

    let has_rows = db
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Postgres,
            "SELECT 1 FROM categories LIMIT 1".to_owned(),
        ))
        .await?
        .is_some();

    if !has_rows {
        let tx = db.begin().await?;
        seed_data(&tx).await?;
        sync_sequences(&tx).await?;
        tx.commit().await?;
    }

    backfill_display_units(db).await?;

    Ok(())
}

async fn sync_sequences<C: ConnectionTrait>(db: &C) -> Result<()> {
    for table in ["categories", "compounds", "sources", "formulations"] {
        db.execute_raw(Statement::from_string(
            DatabaseBackend::Postgres,
            format!(
                "SELECT setval(pg_get_serial_sequence('{table}', 'id'), COALESCE((SELECT MAX(id) FROM {table}), 1))"
            ),
        ))
        .await?;
    }
    Ok(())
}

async fn backfill_display_units(db: &DatabaseConnection) -> Result<()> {
    let seed_content = include_str!("../data/seed.json");
    let value: serde_json::Value = serde_json::from_str(seed_content)?;
    let Some(compounds) = value["compounds"].as_array() else {
        return Ok(());
    };

    for compound in compounds {
        let (Some(slug), Some(unit)) =
            (compound["slug"].as_str(), compound["display_unit"].as_str())
        else {
            continue;
        };
        let ratio = compound["display_unit_ratio"].as_f64().unwrap_or(1.0);
        db.execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "UPDATE compounds SET display_unit = $1, display_unit_ratio = $2 \
             WHERE slug = $3 AND display_unit IS NULL",
            [unit.into(), ratio.into(), slug.into()],
        ))
        .await?;
    }

    Ok(())
}

async fn seed_data<C: ConnectionTrait>(db: &C) -> Result<()> {
    info!("Seeding pharmaceutical database from seed.json...");
    let v: serde_json::Value = serde_json::from_str(include_str!("../data/seed.json"))?;

    let mut categories: Vec<Vec<Value>> = Vec::new();
    let mut category_locales: Vec<Vec<Value>> = Vec::new();
    for cat in v["categories"].as_array().into_iter().flatten() {
        let id = json_i64(cat, "id")?;
        let slug = json_str(cat, "slug")?;
        categories.push(vec![id.into(), slug.into()]);

        for (loc, name) in cat["locales"].as_object().into_iter().flatten() {
            category_locales.push(vec![
                id.into(),
                loc.as_str().into(),
                name.as_str().unwrap_or_default().into(),
            ]);
        }
    }
    insert_rows(db, "categories (id, slug)", &categories).await?;
    insert_rows(
        db,
        "category_locales (category_id, locale, name)",
        &category_locales,
    )
    .await?;

    let mut models: Vec<Vec<Value>> = Vec::new();
    for m in v["models"].as_array().into_iter().flatten() {
        models.push(vec![
            json_str(m, "id")?.into(),
            json_str(m, "name")?.into(),
            json_str(m, "description")?.into(),
            serde_json::to_string(&m["parameters"])?.into(),
        ]);
    }
    insert_rows(db, "models (id, name, description, parameters)", &models).await?;

    let mut compounds: Vec<Vec<Value>> = Vec::new();
    let mut compound_locales: Vec<Vec<Value>> = Vec::new();
    let mut compound_aliases: Vec<Vec<Value>> = Vec::new();
    for c in v["compounds"].as_array().into_iter().flatten() {
        let id = json_i64(c, "id")?;
        compounds.push(vec![
            id.into(),
            json_i64(c, "category_id")?.into(),
            json_str(c, "slug")?.into(),
            Value::String(opt_str(c, "display_unit")),
            Value::Double(opt_f64(c, "display_unit_ratio")),
        ]);

        for (loc, name) in c["locales"].as_object().into_iter().flatten() {
            compound_locales.push(vec![
                id.into(),
                loc.as_str().into(),
                name.as_str().unwrap_or_default().into(),
            ]);
        }

        for alias in c["aliases"].as_array().into_iter().flatten() {
            if let Some(alias) = alias.as_str() {
                compound_aliases.push(vec![id.into(), alias.into()]);
            }
        }
    }
    insert_rows(
        db,
        "compounds (id, category_id, slug, display_unit, display_unit_ratio)",
        &compounds,
    )
    .await?;
    insert_rows(
        db,
        "compound_locales (compound_id, locale, name)",
        &compound_locales,
    )
    .await?;
    insert_rows(
        db,
        "compound_aliases (compound_id, alias)",
        &compound_aliases,
    )
    .await?;

    let mut sources: Vec<Vec<Value>> = Vec::new();
    for s in v["sources"].as_array().into_iter().flatten() {
        sources.push(vec![
            json_i64(s, "id")?.into(),
            Value::String(opt_str(s, "url")),
            json_str(s, "title")?.into(),
            Value::String(opt_str(s, "notes")),
            json_str(s, "source_type")?.into(),
        ]);
    }
    insert_rows(db, "sources (id, url, title, notes, source_type)", &sources).await?;

    let mut formulations: Vec<Vec<Value>> = Vec::new();
    let mut formulation_locales: Vec<Vec<Value>> = Vec::new();
    let mut formulation_sources: Vec<Vec<Value>> = Vec::new();
    for f in v["formulations"].as_array().into_iter().flatten() {
        let id = json_i64(f, "id")?;
        formulations.push(vec![
            id.into(),
            json_i64(f, "compound_id")?.into(),
            Value::String(opt_str(f, "name")),
            Value::Double(opt_f64(f, "half_life")),
            Value::Double(opt_f64(f, "cmax")),
            Value::Double(opt_f64(f, "tmax")),
            Value::Double(opt_f64(f, "bioavailability")),
            Value::String(opt_str(f, "model_name")),
            Value::String(opt_str(f, "model_version")),
            Value::String(opt_str(f, "multiplier_used")),
            f["data_quality"].as_str().unwrap_or("unverified").into(),
            Value::String(opt_str(f, "notes")),
        ]);

        for (loc, name) in f["locales"].as_object().into_iter().flatten() {
            formulation_locales.push(vec![
                id.into(),
                loc.as_str().into(),
                name.as_str().unwrap_or_default().into(),
            ]);
        }

        for source_id in f["source_ids"].as_array().into_iter().flatten() {
            let source_id = source_id
                .as_i64()
                .ok_or_else(|| anyhow!("seed: source_ids must be integers"))?;
            formulation_sources.push(vec![id.into(), source_id.into()]);
        }
    }
    insert_rows(
        db,
        "formulations (id, compound_id, name, half_life_days, c_max, tmax, bioavailability, \
         model_name, model_version, multiplier_used, data_quality, notes)",
        &formulations,
    )
    .await?;
    insert_rows(
        db,
        "formulation_locales (formulation_id, locale, name)",
        &formulation_locales,
    )
    .await?;
    insert_rows(
        db,
        "formulation_sources (formulation_id, source_id)",
        &formulation_sources,
    )
    .await?;

    info!("Database successfully seeded!");
    Ok(())
}

const MAX_SEED_PARAMS: usize = 5000;

async fn insert_rows<C: ConnectionTrait>(db: &C, target: &str, rows: &[Vec<Value>]) -> Result<()> {
    let Some(width) = rows.first().map(Vec::len).filter(|width| *width > 0) else {
        return Ok(());
    };
    let rows_per_statement = (MAX_SEED_PARAMS / width).max(1);

    for chunk in rows.chunks(rows_per_statement) {
        let mut values = Vec::with_capacity(chunk.len() * width);
        let mut tuples = Vec::with_capacity(chunk.len());

        for row in chunk {
            let start = values.len() + 1;
            let placeholders = (start..start + row.len())
                .map(|index| format!("${index}"))
                .collect::<Vec<_>>()
                .join(", ");
            tuples.push(format!("({placeholders})"));
            values.extend(row.iter().cloned());
        }

        let sql = format!("INSERT INTO {target} VALUES {}", tuples.join(", "));
        db.execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            sql,
            values,
        ))
        .await?;
    }

    Ok(())
}

fn json_i64(value: &serde_json::Value, key: &str) -> Result<i64> {
    value[key]
        .as_i64()
        .ok_or_else(|| anyhow!("seed: missing integer '{key}'"))
}

fn json_str<'a>(value: &'a serde_json::Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .ok_or_else(|| anyhow!("seed: missing string '{key}'"))
}

fn opt_str(value: &serde_json::Value, key: &str) -> Option<String> {
    value[key].as_str().map(str::to_owned)
}

fn opt_f64(value: &serde_json::Value, key: &str) -> Option<f64> {
    value[key].as_f64()
}
