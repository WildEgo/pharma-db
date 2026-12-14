use anyhow::{Result, anyhow};
use db_common::database::sqlite_options;
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, DbErr,
    Statement, TransactionTrait, Value,
};
use tracing::info;

pub async fn connect() -> Result<DatabaseConnection, DbErr> {
    let database_url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://pharma.db?mode=rwc".to_string());
    connect_with_url(&database_url).await
}

pub async fn connect_with_url(database_url: &str) -> Result<DatabaseConnection, DbErr> {
    connect_with_options(sqlite_options(database_url)).await
}

/// Test-only connection that enables SQLx statement logging, so integration
/// tests can count the queries a request executes.
#[doc(hidden)]
pub async fn connect_with_url_logging(database_url: &str) -> Result<DatabaseConnection, DbErr> {
    let mut options = sqlite_options(database_url);
    options.sqlx_logging(true);
    options.sqlx_logging_level(log::LevelFilter::Info);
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
/// so a comment or a trigger body containing one cannot break them.
const MIGRATIONS: &[&[&str]] = &[&[
    r#"CREATE TABLE IF NOT EXISTS categories (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            slug TEXT NOT NULL UNIQUE
        )"#,
    r#"CREATE TABLE IF NOT EXISTS category_locales (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE CASCADE,
            locale TEXT NOT NULL,
            name TEXT NOT NULL,
            UNIQUE(category_id, locale)
        )"#,
    r#"CREATE TABLE IF NOT EXISTS compounds (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE RESTRICT,
            slug TEXT NOT NULL UNIQUE,
            display_unit TEXT,
            display_unit_ratio REAL
        )"#,
    r#"CREATE TABLE IF NOT EXISTS compound_locales (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            compound_id INTEGER NOT NULL REFERENCES compounds(id) ON DELETE CASCADE,
            locale TEXT NOT NULL,
            name TEXT NOT NULL,
            UNIQUE(compound_id, locale)
        )"#,
    r#"CREATE TABLE IF NOT EXISTS compound_aliases (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            compound_id INTEGER NOT NULL REFERENCES compounds(id) ON DELETE CASCADE,
            alias TEXT NOT NULL
        )"#,
    r#"CREATE TABLE IF NOT EXISTS models (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            description TEXT NOT NULL,
            parameters TEXT NOT NULL
        )"#,
    r#"CREATE TABLE IF NOT EXISTS formulations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            compound_id INTEGER NOT NULL REFERENCES compounds(id) ON DELETE CASCADE,
            name TEXT,
            half_life_days REAL,
            cmax REAL,
            tmax REAL,
            bioavailability REAL,
            model_name TEXT,
            model_version TEXT,
            multiplier_used TEXT,
            data_quality TEXT NOT NULL DEFAULT 'unverified',
            notes TEXT
        )"#,
    r#"CREATE TABLE IF NOT EXISTS formulation_locales (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            formulation_id INTEGER NOT NULL REFERENCES formulations(id) ON DELETE CASCADE,
            locale TEXT NOT NULL,
            name TEXT NOT NULL,
            UNIQUE(formulation_id, locale)
        )"#,
    r#"CREATE TABLE IF NOT EXISTS sources (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            url TEXT UNIQUE,
            title TEXT NOT NULL,
            notes TEXT,
            source_type TEXT NOT NULL DEFAULT 'scientific_study'
        )"#,
    r#"CREATE TABLE IF NOT EXISTS formulation_sources (
            formulation_id INTEGER NOT NULL REFERENCES formulations(id) ON DELETE CASCADE,
            source_id INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
            notes TEXT,
            PRIMARY KEY (formulation_id, source_id)
        )"#,
    r#"-- Indexes
        CREATE INDEX IF NOT EXISTS idx_compounds_category ON compounds(category_id)"#,
    r#"CREATE INDEX IF NOT EXISTS idx_compounds_slug ON compounds(slug)"#,
    r#"CREATE INDEX IF NOT EXISTS idx_formulations_compound ON formulations(compound_id)"#,
    r#"CREATE INDEX IF NOT EXISTS idx_formulations_half_life ON formulations(half_life_days)"#,
    r#"CREATE INDEX IF NOT EXISTS idx_category_locales ON category_locales(locale, category_id)"#,
    r#"CREATE INDEX IF NOT EXISTS idx_compound_locales ON compound_locales(locale, compound_id)"#,
    r#"CREATE INDEX IF NOT EXISTS idx_formulation_locales ON formulation_locales(locale, formulation_id)"#,
]];

async fn migrate(db: &DatabaseConnection) -> Result<()> {
    db.execute_raw(Statement::from_string(
        DatabaseBackend::Sqlite,
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )"
        .to_owned(),
    ))
    .await?;

    let applied: i64 = db
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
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
        for statement in *statements {
            tx.execute_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                (*statement).to_owned(),
            ))
            .await?;
        }
        tx.execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
            "INSERT INTO schema_migrations (version) VALUES (?1)",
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

    // Databases created before display units existed gain the columns here;
    // SQLite has no `ADD COLUMN IF NOT EXISTS`.
    for (table, column, definition) in [
        ("compounds", "display_unit", "TEXT"),
        ("compounds", "display_unit_ratio", "REAL"),
    ] {
        if !column_exists(db, table, column).await? {
            db.execute_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
            ))
            .await?;
        }
    }

    // FTS5 Tables. `remove_diacritics 2` folds accents, so "acucar" finds
    // "Açúcar", matching the food catalogue's search behaviour.
    let fts_ddl = r#"
        CREATE VIRTUAL TABLE IF NOT EXISTS compound_locales_fts USING fts5(
            name,
            content='compound_locales',
            content_rowid='id',
            tokenize='unicode61 remove_diacritics 2'
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS compound_aliases_fts USING fts5(
            alias,
            content='compound_aliases',
            content_rowid='id',
            tokenize='unicode61 remove_diacritics 2'
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS formulation_locales_fts USING fts5(
            name,
            content='formulation_locales',
            content_rowid='id',
            tokenize='unicode61 remove_diacritics 2'
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS sources_fts USING fts5(
            title,
            notes,
            content='sources',
            content_rowid='id',
            tokenize='unicode61 remove_diacritics 2'
        );
    "#;

    // `CREATE VIRTUAL TABLE IF NOT EXISTS` cannot change a tokenizer already
    // recorded in the schema, so a database created before accent folding keeps
    // the old one. Drop those indexes once (their content tables are untouched)
    // so they are recreated and rebuilt below.
    let fts_tables = [
        "compound_locales_fts",
        "compound_aliases_fts",
        "formulation_locales_fts",
        "sources_fts",
    ];
    let mut stale_fts = Vec::new();
    for table in fts_tables {
        if !fts_tokenizer_is_current(db, table).await? {
            stale_fts.push(table);
        }
    }
    for table in &stale_fts {
        info!(
            table,
            "recreating FTS index with accent-insensitive tokenizer"
        );
        db.execute_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            format!("DROP TABLE {table}"),
        ))
        .await?;
    }

    for stmt in fts_ddl.split(';') {
        let trimmed = stmt.trim();
        if !trimmed.is_empty() {
            db.execute_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                trimmed.to_owned(),
            ))
            .await?;
        }
    }

    for table in &stale_fts {
        db.execute_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            format!("INSERT INTO {table}({table}) VALUES('rebuild')"),
        ))
        .await?;
    }

    // Keep the external-content indexes in sync with their content tables, so
    // a mutation only re-indexes the rows it touched. Without these, search
    // returned stale tokens and every write had to rebuild the whole index.
    // Each statement runs whole: a trigger body contains semicolons, so the
    // naive `split(';')` used for plain DDL would tear it apart.
    let fts_triggers: &[&str] = &[
        "CREATE TRIGGER IF NOT EXISTS compound_locales_fts_ai AFTER INSERT ON compound_locales BEGIN
            INSERT INTO compound_locales_fts(rowid, name) VALUES (new.id, new.name);
        END",
        "CREATE TRIGGER IF NOT EXISTS compound_locales_fts_ad AFTER DELETE ON compound_locales BEGIN
            INSERT INTO compound_locales_fts(compound_locales_fts, rowid, name) VALUES ('delete', old.id, old.name);
        END",
        "CREATE TRIGGER IF NOT EXISTS compound_locales_fts_au AFTER UPDATE ON compound_locales BEGIN
            INSERT INTO compound_locales_fts(compound_locales_fts, rowid, name) VALUES ('delete', old.id, old.name);
            INSERT INTO compound_locales_fts(rowid, name) VALUES (new.id, new.name);
        END",
        "CREATE TRIGGER IF NOT EXISTS compound_aliases_fts_ai AFTER INSERT ON compound_aliases BEGIN
            INSERT INTO compound_aliases_fts(rowid, alias) VALUES (new.id, new.alias);
        END",
        "CREATE TRIGGER IF NOT EXISTS compound_aliases_fts_ad AFTER DELETE ON compound_aliases BEGIN
            INSERT INTO compound_aliases_fts(compound_aliases_fts, rowid, alias) VALUES ('delete', old.id, old.alias);
        END",
        "CREATE TRIGGER IF NOT EXISTS compound_aliases_fts_au AFTER UPDATE ON compound_aliases BEGIN
            INSERT INTO compound_aliases_fts(compound_aliases_fts, rowid, alias) VALUES ('delete', old.id, old.alias);
            INSERT INTO compound_aliases_fts(rowid, alias) VALUES (new.id, new.alias);
        END",
        "CREATE TRIGGER IF NOT EXISTS formulation_locales_fts_ai AFTER INSERT ON formulation_locales BEGIN
            INSERT INTO formulation_locales_fts(rowid, name) VALUES (new.id, new.name);
        END",
        "CREATE TRIGGER IF NOT EXISTS formulation_locales_fts_ad AFTER DELETE ON formulation_locales BEGIN
            INSERT INTO formulation_locales_fts(formulation_locales_fts, rowid, name) VALUES ('delete', old.id, old.name);
        END",
        "CREATE TRIGGER IF NOT EXISTS formulation_locales_fts_au AFTER UPDATE ON formulation_locales BEGIN
            INSERT INTO formulation_locales_fts(formulation_locales_fts, rowid, name) VALUES ('delete', old.id, old.name);
            INSERT INTO formulation_locales_fts(rowid, name) VALUES (new.id, new.name);
        END",
        "CREATE TRIGGER IF NOT EXISTS sources_fts_ai AFTER INSERT ON sources BEGIN
            INSERT INTO sources_fts(rowid, title, notes) VALUES (new.id, new.title, COALESCE(new.notes, ''));
        END",
        "CREATE TRIGGER IF NOT EXISTS sources_fts_ad AFTER DELETE ON sources BEGIN
            INSERT INTO sources_fts(sources_fts, rowid, title, notes) VALUES ('delete', old.id, old.title, COALESCE(old.notes, ''));
        END",
        "CREATE TRIGGER IF NOT EXISTS sources_fts_au AFTER UPDATE ON sources BEGIN
            INSERT INTO sources_fts(sources_fts, rowid, title, notes) VALUES ('delete', old.id, old.title, COALESCE(old.notes, ''));
            INSERT INTO sources_fts(rowid, title, notes) VALUES (new.id, new.title, COALESCE(new.notes, ''));
        END",
    ];

    for trigger in fts_triggers {
        db.execute_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            (*trigger).to_owned(),
        ))
        .await?;
    }

    // Check if seeded
    let has_rows = db
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            "SELECT 1 FROM categories LIMIT 1".to_owned(),
        ))
        .await?
        .is_some();

    if !has_rows {
        // One transaction keeps a failed seed from leaving a half-built
        // catalogue that would never be seeded again.
        let tx = db.begin().await?;
        seed_data(&tx).await?;
        tx.commit().await?;
    }

    // Seed-provided display units also reach databases seeded before the
    // columns existed, without overwriting values edited through the API.
    backfill_display_units(db).await?;

    Ok(())
}

async fn fts_tokenizer_is_current(db: &DatabaseConnection, table: &str) -> Result<bool> {
    let row = db
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table.into()],
        ))
        .await?;

    Ok(match row {
        None => true,
        Some(row) => row
            .try_get::<String>("", "sql")
            .map(|sql| sql.contains("remove_diacritics"))
            .unwrap_or(true),
    })
}

async fn column_exists(db: &DatabaseConnection, table: &str, column: &str) -> Result<bool> {
    let rows = db
        .query_all_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            format!("PRAGMA table_info({table})"),
        ))
        .await?;
    Ok(rows.iter().any(|row| {
        row.try_get::<String>("", "name")
            .map(|name| name == column)
            .unwrap_or(false)
    }))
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
            DatabaseBackend::Sqlite,
            "UPDATE compounds SET display_unit = ?1, display_unit_ratio = ?2 \
             WHERE slug = ?3 AND display_unit IS NULL",
            [unit.into(), ratio.into(), slug.into()],
        ))
        .await?;
    }

    Ok(())
}

async fn seed_data<C: ConnectionTrait>(db: &C) -> Result<()> {
    info!("Seeding pharmaceutical database from seed.json...");
    let v: serde_json::Value = serde_json::from_str(include_str!("../data/seed.json"))?;

    // Rows are collected per table and written in batched multi-row inserts,
    // so a seed costs a handful of statements instead of one per row.

    // 1. Categories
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

    // 2. Models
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

    // 3. Compounds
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

    // 4. Sources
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

    // 5. Formulations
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
        "formulations (id, compound_id, name, half_life_days, cmax, tmax, bioavailability, \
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

    // The FTS indexes are maintained by triggers as rows are inserted above.

    info!("Database successfully seeded!");
    Ok(())
}

/// Keeps a batched insert under SQLite's bind-variable limit.
const MAX_SEED_PARAMS: usize = 900;

/// Writes `rows` into `target` (a table plus its column list) as multi-row
/// inserts, chunked so one statement never binds too many parameters.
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
                .map(|index| format!("?{index}"))
                .collect::<Vec<_>>()
                .join(", ");
            tuples.push(format!("({placeholders})"));
            values.extend(row.iter().cloned());
        }

        let sql = format!("INSERT INTO {target} VALUES {}", tuples.join(", "));
        db.execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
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
