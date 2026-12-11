use anyhow::Result;
use db_common::database::{analyze_if_needed, sqlite_options};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, DbErr,
    Statement, TransactionTrait,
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

    analyze_if_needed(&db).await?;

    Ok(db)
}

async fn init_schema_and_seed(db: &DatabaseConnection) -> Result<()> {
    // 1. Create tables
    let schema_ddl = r#"
        CREATE TABLE IF NOT EXISTS categories (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            slug TEXT NOT NULL UNIQUE
        );

        CREATE TABLE IF NOT EXISTS category_locales (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE CASCADE,
            locale TEXT NOT NULL,
            name TEXT NOT NULL,
            UNIQUE(category_id, locale)
        );

        CREATE TABLE IF NOT EXISTS compounds (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE RESTRICT,
            slug TEXT NOT NULL UNIQUE,
            display_unit TEXT,
            display_unit_ratio REAL
        );

        CREATE TABLE IF NOT EXISTS compound_locales (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            compound_id INTEGER NOT NULL REFERENCES compounds(id) ON DELETE CASCADE,
            locale TEXT NOT NULL,
            name TEXT NOT NULL,
            UNIQUE(compound_id, locale)
        );

        CREATE TABLE IF NOT EXISTS compound_aliases (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            compound_id INTEGER NOT NULL REFERENCES compounds(id) ON DELETE CASCADE,
            alias TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS models (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            description TEXT NOT NULL,
            parameters TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS formulations (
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
        );

        CREATE TABLE IF NOT EXISTS formulation_locales (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            formulation_id INTEGER NOT NULL REFERENCES formulations(id) ON DELETE CASCADE,
            locale TEXT NOT NULL,
            name TEXT NOT NULL,
            UNIQUE(formulation_id, locale)
        );

        CREATE TABLE IF NOT EXISTS sources (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            url TEXT UNIQUE,
            title TEXT NOT NULL,
            notes TEXT,
            source_type TEXT NOT NULL DEFAULT 'scientific_study'
        );

        CREATE TABLE IF NOT EXISTS formulation_sources (
            formulation_id INTEGER NOT NULL REFERENCES formulations(id) ON DELETE CASCADE,
            source_id INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
            notes TEXT,
            PRIMARY KEY (formulation_id, source_id)
        );

        -- Indexes
        CREATE INDEX IF NOT EXISTS idx_compounds_category ON compounds(category_id);
        CREATE INDEX IF NOT EXISTS idx_compounds_slug ON compounds(slug);
        CREATE INDEX IF NOT EXISTS idx_formulations_compound ON formulations(compound_id);
        CREATE INDEX IF NOT EXISTS idx_formulations_half_life ON formulations(half_life_days);
        CREATE INDEX IF NOT EXISTS idx_category_locales ON category_locales(locale, category_id);
        CREATE INDEX IF NOT EXISTS idx_compound_locales ON compound_locales(locale, compound_id);
        CREATE INDEX IF NOT EXISTS idx_formulation_locales ON formulation_locales(locale, formulation_id);
    "#;

    for stmt in schema_ddl.split(';') {
        let trimmed = stmt.trim();
        if !trimmed.is_empty() {
            db.execute_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                trimmed.to_owned(),
            ))
            .await?;
        }
    }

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

    // FTS5 Tables
    let fts_ddl = r#"
        CREATE VIRTUAL TABLE IF NOT EXISTS compound_locales_fts USING fts5(
            name,
            content='compound_locales',
            content_rowid='id'
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS compound_aliases_fts USING fts5(
            alias,
            content='compound_aliases',
            content_rowid='id'
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS formulation_locales_fts USING fts5(
            name,
            content='formulation_locales',
            content_rowid='id'
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS sources_fts USING fts5(
            title,
            notes,
            content='sources',
            content_rowid='id'
        );
    "#;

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
    let seed_content = include_str!("../data/seed.json");
    let v: serde_json::Value = serde_json::from_str(seed_content)?;

    // 1. Categories
    if let Some(categories) = v["categories"].as_array() {
        for cat in categories {
            let id = cat["id"].as_i64().unwrap();
            let slug = cat["slug"].as_str().unwrap();
            db.execute_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                format!("INSERT INTO categories (id, slug) VALUES ({id}, '{slug}')"),
            ))
            .await?;

            if let Some(locales) = cat["locales"].as_object() {
                for (loc, name) in locales {
                    let n = name.as_str().unwrap().replace('\'', "''");
                    db.execute_raw(Statement::from_string(
                        DatabaseBackend::Sqlite,
                        format!(
                            "INSERT INTO category_locales (category_id, locale, name) VALUES ({id}, '{loc}', '{n}')"
                        ),
                    ))
                    .await?;
                }
            }
        }
    }

    // 2. Models
    if let Some(models) = v["models"].as_array() {
        for m in models {
            let id = m["id"].as_str().unwrap();
            let name = m["name"].as_str().unwrap().replace('\'', "''");
            let desc = m["description"].as_str().unwrap().replace('\'', "''");
            let params = serde_json::to_string(&m["parameters"])?.replace('\'', "''");
            db.execute_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                format!(
                    "INSERT INTO models (id, name, description, parameters) VALUES ('{id}', '{name}', '{desc}', '{params}')"
                ),
            ))
            .await?;
        }
    }

    // 3. Compounds
    if let Some(compounds) = v["compounds"].as_array() {
        for c in compounds {
            let id = c["id"].as_i64().unwrap();
            let cat_id = c["category_id"].as_i64().unwrap();
            let slug = c["slug"].as_str().unwrap();
            let unit_sql = c["display_unit"]
                .as_str()
                .map(|u| format!("'{}'", u.replace('\'', "''")))
                .unwrap_or_else(|| "NULL".to_string());
            let ratio_sql = c["display_unit_ratio"]
                .as_f64()
                .map(|v| v.to_string())
                .unwrap_or_else(|| "NULL".to_string());

            db.execute_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                format!(
                    "INSERT INTO compounds (id, category_id, slug, display_unit, display_unit_ratio) \
                     VALUES ({id}, {cat_id}, '{slug}', {unit_sql}, {ratio_sql})"
                ),
            ))
            .await?;

            if let Some(locales) = c["locales"].as_object() {
                for (loc, name) in locales {
                    let n = name.as_str().unwrap().replace('\'', "''");
                    db.execute_raw(Statement::from_string(
                        DatabaseBackend::Sqlite,
                        format!(
                            "INSERT INTO compound_locales (compound_id, locale, name) VALUES ({id}, '{loc}', '{n}')"
                        ),
                    ))
                    .await?;
                }
            }

            if let Some(aliases) = c["aliases"].as_array() {
                for a in aliases {
                    if let Some(alias_str) = a.as_str() {
                        let a_esc = alias_str.replace('\'', "''");
                        db.execute_raw(Statement::from_string(
                            DatabaseBackend::Sqlite,
                            format!(
                                "INSERT INTO compound_aliases (compound_id, alias) VALUES ({id}, '{a_esc}')"
                            ),
                        ))
                        .await?;
                    }
                }
            }
        }
    }

    // 4. Sources
    if let Some(sources) = v["sources"].as_array() {
        for s in sources {
            let id = s["id"].as_i64().unwrap();
            let url_sql = s["url"]
                .as_str()
                .map(|u| format!("'{}'", u.replace('\'', "''")))
                .unwrap_or_else(|| "NULL".to_string());
            let title = s["title"].as_str().unwrap().replace('\'', "''");
            let notes_sql = s["notes"]
                .as_str()
                .map(|n| format!("'{}'", n.replace('\'', "''")))
                .unwrap_or_else(|| "NULL".to_string());
            let s_type = s["source_type"].as_str().unwrap();

            db.execute_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                format!(
                    "INSERT INTO sources (id, url, title, notes, source_type) VALUES ({id}, {url_sql}, '{title}', {notes_sql}, '{s_type}')"
                ),
            ))
            .await?;
        }
    }

    // 5. Formulations
    if let Some(formulations) = v["formulations"].as_array() {
        for f in formulations {
            let id = f["id"].as_i64().unwrap();
            let compound_id = f["compound_id"].as_i64().unwrap();
            let name_sql = f["name"]
                .as_str()
                .map(|n| format!("'{}'", n.replace('\'', "''")))
                .unwrap_or_else(|| "NULL".to_string());
            let hl_sql = f["half_life"]
                .as_f64()
                .map(|v| v.to_string())
                .unwrap_or_else(|| "NULL".to_string());
            let cmax_sql = f["cmax"]
                .as_f64()
                .map(|v| v.to_string())
                .unwrap_or_else(|| "NULL".to_string());
            let tmax_sql = f["tmax"]
                .as_f64()
                .map(|v| v.to_string())
                .unwrap_or_else(|| "NULL".to_string());
            let bio_sql = f["bioavailability"]
                .as_f64()
                .map(|v| v.to_string())
                .unwrap_or_else(|| "NULL".to_string());
            let model_name_sql = f["model_name"]
                .as_str()
                .map(|m| format!("'{}'", m.replace('\'', "''")))
                .unwrap_or_else(|| "NULL".to_string());
            let model_ver_sql = f["model_version"]
                .as_str()
                .map(|v| format!("'{}'", v.replace('\'', "''")))
                .unwrap_or_else(|| "NULL".to_string());
            let mult_sql = f["multiplier_used"]
                .as_str()
                .map(|m| format!("'{}'", m.replace('\'', "''")))
                .unwrap_or_else(|| "NULL".to_string());
            let quality = f["data_quality"].as_str().unwrap_or("unverified");
            let notes_sql = f["notes"]
                .as_str()
                .map(|n| format!("'{}'", n.replace('\'', "''")))
                .unwrap_or_else(|| "NULL".to_string());

            db.execute_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                format!(
                    "INSERT INTO formulations (id, compound_id, name, half_life_days, cmax, tmax, bioavailability, model_name, model_version, multiplier_used, data_quality, notes)
                     VALUES ({id}, {compound_id}, {name_sql}, {hl_sql}, {cmax_sql}, {tmax_sql}, {bio_sql}, {model_name_sql}, {model_ver_sql}, {mult_sql}, '{quality}', {notes_sql})"
                ),
            ))
            .await?;

            if let Some(locales) = f["locales"].as_object() {
                for (loc, name) in locales {
                    let n = name.as_str().unwrap().replace('\'', "''");
                    db.execute_raw(Statement::from_string(
                        DatabaseBackend::Sqlite,
                        format!(
                            "INSERT INTO formulation_locales (formulation_id, locale, name) VALUES ({id}, '{loc}', '{n}')"
                        ),
                    ))
                    .await?;
                }
            }

            if let Some(source_ids) = f["source_ids"].as_array() {
                for s_id in source_ids {
                    let s_i = s_id.as_i64().unwrap();
                    db.execute_raw(Statement::from_string(
                        DatabaseBackend::Sqlite,
                        format!(
                            "INSERT OR IGNORE INTO formulation_sources (formulation_id, source_id) VALUES ({id}, {s_i})"
                        ),
                    ))
                    .await?;
                }
            }
        }
    }

    // Populate FTS5 indices
    db.execute_raw(Statement::from_string(
        DatabaseBackend::Sqlite,
        "INSERT INTO compound_locales_fts (rowid, name) SELECT id, name FROM compound_locales"
            .to_owned(),
    ))
    .await?;

    db.execute_raw(Statement::from_string(
        DatabaseBackend::Sqlite,
        "INSERT INTO compound_aliases_fts (rowid, alias) SELECT id, alias FROM compound_aliases"
            .to_owned(),
    ))
    .await?;

    db.execute_raw(Statement::from_string(
        DatabaseBackend::Sqlite,
        "INSERT INTO formulation_locales_fts (rowid, name) SELECT id, name FROM formulation_locales"
            .to_owned(),
    ))
    .await?;

    db.execute_raw(Statement::from_string(
        DatabaseBackend::Sqlite,
        "INSERT INTO sources_fts (rowid, title, notes) SELECT id, title, COALESCE(notes, '') FROM sources"
            .to_owned(),
    ))
    .await?;

    info!("Database successfully seeded!");
    Ok(())
}
