use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DbErr, FromQueryResult, Statement,
    TransactionTrait, Value,
};

use crate::{
    models::{
        NameTranslations, PaginationMeta,
        compound::{
            CompoundCreateRequest, CompoundDetail, CompoundQueryParams, CompoundSortField,
            CompoundSummary, CompoundUpdateRequest, FormulationBrief, PaginatedCompounds,
            SortOrder,
        },
    },
    services::MutationError,
    utils::{fts_query, validate_name, validate_slug},
};

#[derive(Debug, FromQueryResult)]
struct CompoundRow {
    id: i64,
    slug: String,
    name: String,
    category: String,
    formulations_count: i64,
    display_unit: Option<String>,
    display_unit_ratio: Option<f64>,
}

#[derive(Debug, FromQueryResult)]
struct FormulationBriefRow {
    id: i64,
    name: Option<String>,
    half_life_days: Option<f64>,
    cmax: Option<f64>,
    tmax: Option<f64>,
    bioavailability: Option<f64>,
    model_name: Option<String>,
    data_quality: String,
}

#[derive(Debug, FromQueryResult)]
struct AliasRow {
    compound_id: i64,
    alias: String,
}

pub async fn list(
    db: &DatabaseConnection,
    locale: &str,
    params: CompoundQueryParams,
) -> Result<PaginatedCompounds, DbErr> {
    let page = params.page.unwrap_or(1).max(1);
    let limit = params.limit.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * limit;

    let fts_match = params.search.as_deref().and_then(fts_query);

    let order_sql = match (
        params.sort.unwrap_or(CompoundSortField::Id),
        params.order.unwrap_or_default(),
    ) {
        (CompoundSortField::Id, SortOrder::Asc) => "c.id ASC",
        (CompoundSortField::Id, SortOrder::Desc) => "c.id DESC",
        (CompoundSortField::Name, SortOrder::Asc) => "name ASC",
        (CompoundSortField::Name, SortOrder::Desc) => "name DESC",
        (CompoundSortField::Category, SortOrder::Asc) => "category ASC, name ASC",
        (CompoundSortField::Category, SortOrder::Desc) => "category DESC, name ASC",
        (CompoundSortField::Formulations, SortOrder::Asc) => "formulations_count ASC, name ASC",
        (CompoundSortField::Formulations, SortOrder::Desc) => "formulations_count DESC, name ASC",
    };

    // Build query CTE
    let (match_join, match_where) = if let Some(ref expr) = fts_match {
        let escaped = expr.replace('\'', "''");
        let snippet = format!(
            "JOIN (
                SELECT cl.compound_id FROM compound_locales cl
                WHERE to_tsvector('simple', immutable_unaccent(cl.name)) @@ to_tsquery('simple', immutable_unaccent('{escaped}'))
                UNION
                SELECT ca.compound_id FROM compound_aliases ca
                WHERE to_tsvector('simple', immutable_unaccent(ca.alias)) @@ to_tsquery('simple', immutable_unaccent('{escaped}'))
            ) matched ON matched.compound_id = c.id",
        );
        (snippet, "")
    } else {
        ("".to_string(), "")
    };

    // The category filter is bound, never spliced: the count query numbers it
    // from $1, the page query after its locale/limit/offset ($4).
    let parsed_cat_id = params
        .category
        .as_deref()
        .and_then(|cat| cat.trim().parse::<i64>().ok());
    let (count_cat_filter, select_cat_filter) = match (&params.category, parsed_cat_id) {
        (Some(_), Some(_)) => ("AND cat.id = $1", "AND cat.id = $4"),
        (Some(_), None) => (
            "AND (cat.slug = $1 OR LOWER(cat.slug) = LOWER($1))",
            "AND (cat.slug = $4 OR LOWER(cat.slug) = LOWER($4))",
        ),
        (None, _) => ("", ""),
    };

    let count_sql = format!(
        "SELECT COUNT(DISTINCT c.id) as total
         FROM compounds c
         JOIN categories cat ON cat.id = c.category_id
         {match_join}
         WHERE 1=1 {match_where} {count_cat_filter}"
    );

    let select_sql = format!(
        "SELECT
            c.id,
            c.slug,
            COALESCE(
                (
                    SELECT cl.name
                    FROM compound_locales cl
                    WHERE cl.compound_id = c.id
                    ORDER BY CASE WHEN cl.locale = $1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS name,
            COALESCE(
                (
                    SELECT cat_l.name
                    FROM category_locales cat_l
                    WHERE cat_l.category_id = cat.id
                    ORDER BY CASE WHEN cat_l.locale = $1 THEN 0 ELSE 1 END, cat_l.id ASC
                    LIMIT 1
                ),
                cat.slug
            ) AS category,
            (SELECT COUNT(*) FROM formulations f WHERE f.compound_id = c.id) AS formulations_count,
            c.display_unit,
            c.display_unit_ratio,
            COUNT(*) OVER () AS total
        FROM compounds c
        JOIN categories cat ON cat.id = c.category_id
        {match_join}
        WHERE 1=1 {match_where} {select_cat_filter}
        ORDER BY {order_sql}
        LIMIT $2 OFFSET $3"
    );

    let mut select_values: Vec<Value> = vec![locale.into(), limit.into(), offset.into()];
    if let Some(cat_id) = parsed_cat_id {
        select_values.push(cat_id.into());
    } else if let Some(cat) = params.category.as_deref() {
        select_values.push(cat.into());
    }

    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            select_sql,
            select_values,
        ))
        .await?;

    let mut compound_ids = Vec::new();
    let mut compounds = Vec::new();
    let mut total = None;
    for r in rows {
        total = total.or_else(|| r.try_get("", "total").ok());
        let row = CompoundRow::from_query_result(&r, "")?;
        compound_ids.push(row.id);
        compounds.push(row);
    }

    // `COUNT(*) OVER ()` carries the total on every returned row; the count
    // query only runs when the requested page is past the end.
    let total = match total {
        Some(total) => total,
        None => {
            let count_values: Vec<Value> = if let Some(cat_id) = parsed_cat_id {
                vec![cat_id.into()]
            } else {
                params
                    .category
                    .iter()
                    .map(|cat| cat.as_str().into())
                    .collect()
            };
            db.query_one_raw(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                count_sql,
                count_values,
            ))
            .await?
            .ok_or_else(|| DbErr::RecordNotFound("compound count".into()))?
            .try_get("", "total")?
        }
    };

    // Fetch aliases in bulk
    let mut aliases_map: std::collections::HashMap<i64, Vec<String>> =
        std::collections::HashMap::new();
    if !compound_ids.is_empty() {
        let placeholders = (1..=compound_ids.len())
            .map(|index| format!("${index}"))
            .collect::<Vec<_>>()
            .join(", ");
        let aliases_sql = format!(
            "SELECT compound_id, alias FROM compound_aliases WHERE compound_id IN ({placeholders}) ORDER BY id ASC"
        );
        let alias_values = compound_ids
            .iter()
            .map(|id| Value::from(*id))
            .collect::<Vec<_>>();
        let a_rows = db
            .query_all_raw(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                aliases_sql,
                alias_values,
            ))
            .await?;
        for ar in a_rows {
            let row = AliasRow::from_query_result(&ar, "")?;
            aliases_map
                .entry(row.compound_id)
                .or_default()
                .push(row.alias);
        }
    }

    let mut translations = if params.translations.is_some() {
        compound_name_translations(db, &compound_ids).await?
    } else {
        std::collections::BTreeMap::new()
    };

    let data = compounds
        .into_iter()
        .map(|c| {
            let aliases = aliases_map.remove(&c.id).unwrap_or_default();
            CompoundSummary {
                id: c.id,
                name: c.name,
                slug: c.slug,
                category: c.category,
                formulations_count: c.formulations_count,
                aliases,
                display_unit: c.display_unit,
                display_unit_ratio: c.display_unit_ratio,
                translations: translations.remove(&c.id),
            }
        })
        .collect();

    Ok(PaginatedCompounds {
        data,
        pagination: PaginationMeta::new(total, page, limit),
    })
}

/// Every stored name for the given compounds, grouped by compound id.
async fn compound_name_translations(
    db: &DatabaseConnection,
    ids: &[i64],
) -> Result<std::collections::BTreeMap<i64, NameTranslations>, DbErr> {
    if ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }

    let placeholders = (1..=ids.len())
        .map(|index| format!("${index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT compound_id, locale, name FROM compound_locales \
         WHERE compound_id IN ({placeholders})"
    );
    let values = ids
        .iter()
        .map(|id| sea_orm::Value::from(*id))
        .collect::<Vec<_>>();

    let mut translations: std::collections::BTreeMap<i64, NameTranslations> =
        std::collections::BTreeMap::new();
    for row in db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            sql,
            values,
        ))
        .await?
    {
        let id: i64 = row.try_get("", "compound_id")?;
        let locale: String = row.try_get("", "locale")?;
        let name: String = row.try_get("", "name")?;
        translations.entry(id).or_default().insert(locale, name);
    }

    Ok(translations)
}

pub async fn get_by_id(
    db: &DatabaseConnection,
    locale: &str,
    id_or_slug: &str,
) -> Result<Option<CompoundDetail>, DbErr> {
    // A digits-only value addresses the id, everything else the slug; both are
    // bound, and an overflowing numeric string simply falls back to the slug.
    let numeric_id = id_or_slug
        .chars()
        .all(|c| c.is_ascii_digit())
        .then(|| id_or_slug.parse::<i64>().ok())
        .flatten();
    let (where_clause, id_value) = match numeric_id {
        Some(id) => ("c.id = $2", Value::from(id)),
        None => ("c.slug = $2", Value::from(id_or_slug)),
    };

    let sql = format!(
        "SELECT
            c.id,
            c.slug,
            COALESCE(
                (
                    SELECT cl.name
                    FROM compound_locales cl
                    WHERE cl.compound_id = c.id
                    ORDER BY CASE WHEN cl.locale = $1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS name,
            COALESCE(
                (
                    SELECT cat_l.name
                    FROM category_locales cat_l
                    WHERE cat_l.category_id = cat.id
                    ORDER BY CASE WHEN cat_l.locale = $1 THEN 0 ELSE 1 END, cat_l.id ASC
                    LIMIT 1
                ),
                cat.slug
            ) AS category,
            0::bigint as formulations_count,
            c.display_unit,
            c.display_unit_ratio
        FROM compounds c
        JOIN categories cat ON cat.id = c.category_id
        WHERE {where_clause}
        LIMIT 1"
    );

    let row_opt = db
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            sql,
            [locale.into(), id_value],
        ))
        .await?;

    let Some(row) = row_opt else {
        return Ok(None);
    };

    let c = CompoundRow::from_query_result(&row, "")?;

    // Fetch aliases
    let aliases_sql = "SELECT alias FROM compound_aliases WHERE compound_id = $1 ORDER BY id ASC";
    let alias_rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            aliases_sql,
            [c.id.into()],
        ))
        .await?;
    let aliases = alias_rows
        .into_iter()
        .map(|r| r.try_get::<String>("", "alias"))
        .collect::<Result<Vec<_>, _>>()?;

    // Fetch formulations brief
    let form_sql = "SELECT
            f.id,
            COALESCE(
                (
                    SELECT fl.name
                    FROM formulation_locales fl
                    WHERE fl.formulation_id = f.id
                    ORDER BY CASE WHEN fl.locale = $1 THEN 0 ELSE 1 END, fl.id ASC
                    LIMIT 1
                ),
                f.name
            ) AS name,
            f.half_life_days,
            f.c_max AS cmax,
            f.tmax,
            f.bioavailability,
            f.model_name,
            f.data_quality
        FROM formulations f
        WHERE f.compound_id = $2
        ORDER BY f.id ASC";

    let form_rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            form_sql,
            [locale.into(), c.id.into()],
        ))
        .await?;

    let mut formulations = Vec::new();
    for fr in form_rows {
        let f_row = FormulationBriefRow::from_query_result(&fr, "")?;
        formulations.push(FormulationBrief {
            id: f_row.id,
            name: f_row.name,
            half_life_days: f_row.half_life_days,
            cmax: f_row.cmax,
            tmax: f_row.tmax,
            bioavailability: f_row.bioavailability,
            model_name: f_row.model_name,
            data_quality: f_row.data_quality,
        });
    }

    Ok(Some(CompoundDetail {
        id: c.id,
        name: c.name,
        slug: c.slug,
        category: c.category,
        aliases,
        display_unit: c.display_unit,
        display_unit_ratio: c.display_unit_ratio,
        formulations,
    }))
}

pub async fn create(
    db: &DatabaseConnection,
    locale: &str,
    req: CompoundCreateRequest,
) -> Result<CompoundDetail, MutationError> {
    let slug = validate_slug(&req.slug).map_err(MutationError::Invalid)?;
    let names = req
        .name
        .resolve_all(locale)
        .map_err(MutationError::Invalid)?
        .into_iter()
        .map(|(name_locale, text)| {
            let name = validate_name(text, "name").map_err(MutationError::Invalid)?;
            Ok((name_locale, name))
        })
        .collect::<Result<Vec<_>, MutationError>>()?;
    let aliases = normalize_aliases(req.aliases.as_deref())?;
    let display = normalize_display_unit(req.display_unit.as_deref(), req.display_unit_ratio)?;

    let tx = db.begin().await?;

    if !category_exists(&tx, req.category_id).await? {
        return Err(MutationError::Invalid(format!(
            "Category {} not found",
            req.category_id
        )));
    }
    if slug_exists(&tx, &slug, None).await? {
        return Err(MutationError::Conflict(format!(
            "A compound with slug '{slug}' already exists"
        )));
    }

    let inserted = tx
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO compounds (category_id, slug, display_unit, display_unit_ratio)
             VALUES ($1, $2, $3, $4)
             RETURNING id",
            [
                req.category_id.into(),
                slug.into(),
                display.as_ref().map(|(unit, _)| unit.clone()).into(),
                display.as_ref().map(|(_, ratio)| *ratio).into(),
            ],
        ))
        .await?
        .ok_or_else(|| DbErr::Custom("INSERT compounds did not return id".into()))?;
    let id: i64 = inserted.try_get("", "id")?;

    for (name_locale, name) in &names {
        upsert_locale(&tx, id, name_locale, name).await?;
    }
    insert_aliases(&tx, id, &aliases).await?;

    tx.commit().await?;

    get_by_id(db, locale, &id.to_string())
        .await?
        .ok_or_else(|| MutationError::NotFound(format!("Compound {id} not found")))
}

pub async fn update(
    db: &DatabaseConnection,
    locale: &str,
    id_or_slug: &str,
    req: CompoundUpdateRequest,
) -> Result<CompoundDetail, MutationError> {
    let id = resolve_id(db, id_or_slug)
        .await?
        .ok_or_else(|| MutationError::NotFound(format!("Compound '{id_or_slug}' not found")))?;

    let slug = match req.slug.as_deref() {
        Some(raw) => Some(validate_slug(raw).map_err(MutationError::Invalid)?),
        None => None,
    };
    let names = match req.name.as_ref() {
        Some(value) => value
            .resolve_all(locale)
            .map_err(MutationError::Invalid)?
            .into_iter()
            .map(|(name_locale, text)| {
                let name = validate_name(text, "name").map_err(MutationError::Invalid)?;
                Ok((name_locale, name))
            })
            .collect::<Result<Vec<_>, MutationError>>()?,
        None => Vec::new(),
    };
    let aliases = match req.aliases.as_deref() {
        Some(values) => Some(normalize_aliases(Some(values))?),
        None => None,
    };
    let display = display_update(&req)?;

    let tx = db.begin().await?;

    if let Some(slug) = &slug
        && slug_exists(&tx, slug, Some(id)).await?
    {
        return Err(MutationError::Conflict(format!(
            "A compound with slug '{slug}' already exists"
        )));
    }
    if let Some(category_id) = req.category_id
        && !category_exists(&tx, category_id).await?
    {
        return Err(MutationError::Invalid(format!(
            "Category {category_id} not found"
        )));
    }

    tx.execute_raw(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "UPDATE compounds SET slug = COALESCE($1, slug), category_id = COALESCE($2, category_id) WHERE id = $3",
        [slug.into(), req.category_id.into(), id.into()],
    ))
    .await?;

    match display {
        Some(DisplayUpdate::Clear) => {
            tx.execute_raw(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE compounds SET display_unit = NULL, display_unit_ratio = NULL WHERE id = $1",
                [id.into()],
            ))
            .await?;
        }
        Some(DisplayUpdate::Set(unit, ratio)) => {
            tx.execute_raw(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE compounds SET display_unit = $1, display_unit_ratio = $2 WHERE id = $3",
                [unit.into(), ratio.into(), id.into()],
            ))
            .await?;
        }
        Some(DisplayUpdate::Ratio(ratio)) => {
            tx.execute_raw(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE compounds SET display_unit_ratio = $1 WHERE id = $2",
                [ratio.into(), id.into()],
            ))
            .await?;
        }
        None => {}
    }

    for (name_locale, name) in &names {
        upsert_locale(&tx, id, name_locale, name).await?;
    }
    if let Some(aliases) = &aliases {
        tx.execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "DELETE FROM compound_aliases WHERE compound_id = $1",
            [id.into()],
        ))
        .await?;
        insert_aliases(&tx, id, aliases).await?;
    }

    tx.commit().await?;

    get_by_id(db, locale, &id.to_string())
        .await?
        .ok_or_else(|| MutationError::NotFound(format!("Compound {id} not found")))
}

pub async fn delete(db: &DatabaseConnection, id_or_slug: &str) -> Result<(), MutationError> {
    let id = resolve_id(db, id_or_slug)
        .await?
        .ok_or_else(|| MutationError::NotFound(format!("Compound '{id_or_slug}' not found")))?;

    let tx = db.begin().await?;

    let deleted = tx
        .execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "DELETE FROM compounds WHERE id = $1",
            [id.into()],
        ))
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(MutationError::NotFound(format!("Compound {id} not found")));
    }

    tx.commit().await?;

    Ok(())
}

/// Whether a compound exists, by id or slug, without loading its aggregates.
pub async fn exists(db: &DatabaseConnection, id_or_slug: &str) -> Result<bool, DbErr> {
    Ok(resolve_id(db, id_or_slug).await?.is_some())
}

async fn resolve_id(db: &DatabaseConnection, id_or_slug: &str) -> Result<Option<i64>, DbErr> {
    let row = if !id_or_slug.is_empty() && id_or_slug.chars().all(|c| c.is_ascii_digit()) {
        let id: i64 = id_or_slug.parse().unwrap_or_default();
        db.query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT id FROM compounds WHERE id = $1",
            [id.into()],
        ))
        .await?
    } else {
        db.query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT id FROM compounds WHERE slug = $1",
            [id_or_slug.into()],
        ))
        .await?
    };

    row.map(|row| row.try_get("", "id")).transpose()
}

async fn category_exists<C: ConnectionTrait>(conn: &C, category_id: i64) -> Result<bool, DbErr> {
    let row = conn
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT 1 FROM categories WHERE id = $1",
            [category_id.into()],
        ))
        .await?;
    Ok(row.is_some())
}

async fn slug_exists<C: ConnectionTrait>(
    conn: &C,
    slug: &str,
    exclude_id: Option<i64>,
) -> Result<bool, DbErr> {
    let row = conn
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT 1 FROM compounds WHERE slug = $1 AND id != COALESCE($2, -1)",
            [slug.into(), exclude_id.into()],
        ))
        .await?;
    Ok(row.is_some())
}

async fn upsert_locale<C: ConnectionTrait>(
    conn: &C,
    compound_id: i64,
    locale: &str,
    name: &str,
) -> Result<(), DbErr> {
    conn.execute_raw(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "INSERT INTO compound_locales (compound_id, locale, name) VALUES ($1, $2, $3)
         ON CONFLICT(compound_id, locale) DO UPDATE SET name = excluded.name",
        [compound_id.into(), locale.into(), name.into()],
    ))
    .await?;
    Ok(())
}

async fn insert_aliases<C: ConnectionTrait>(
    conn: &C,
    compound_id: i64,
    aliases: &[String],
) -> Result<(), DbErr> {
    for alias in aliases {
        conn.execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO compound_aliases (compound_id, alias) VALUES ($1, $2)",
            [compound_id.into(), alias.clone().into()],
        ))
        .await?;
    }
    Ok(())
}

/// Turns the request's optional display unit and ratio into a validated pair.
///
/// A unit without a ratio means one display unit per milligram; a ratio without
/// a unit is ignored because there is nothing to display it in.
fn normalize_display_unit(
    unit: Option<&str>,
    ratio: Option<f64>,
) -> Result<Option<(String, f64)>, MutationError> {
    let Some(unit) = unit.map(str::trim).filter(|unit| !unit.is_empty()) else {
        return Ok(None);
    };
    if unit.chars().count() > 16 {
        return Err(MutationError::Invalid(
            "display_unit must be at most 16 characters".into(),
        ));
    }
    let ratio = ratio.unwrap_or(1.0);
    validate_display_ratio(ratio)?;
    Ok(Some((unit.to_string(), ratio)))
}

fn validate_display_ratio(ratio: f64) -> Result<(), MutationError> {
    if !ratio.is_finite() || ratio <= 0.0 {
        return Err(MutationError::Invalid(
            "display_unit_ratio must be a positive number".into(),
        ));
    }
    Ok(())
}

enum DisplayUpdate {
    Clear,
    Set(String, f64),
    Ratio(f64),
}

fn display_update(req: &CompoundUpdateRequest) -> Result<Option<DisplayUpdate>, MutationError> {
    if req.clear_display_unit.unwrap_or(false) {
        return Ok(Some(DisplayUpdate::Clear));
    }

    match req.display_unit.as_ref() {
        Some(Some(unit)) => {
            let ratio = req.display_unit_ratio.flatten();
            match normalize_display_unit(Some(unit), ratio)? {
                Some((unit, ratio)) => Ok(Some(DisplayUpdate::Set(unit, ratio))),
                None => Ok(Some(DisplayUpdate::Clear)),
            }
        }
        Some(None) => Ok(Some(DisplayUpdate::Clear)),
        None => match req.display_unit_ratio.flatten() {
            Some(ratio) => {
                validate_display_ratio(ratio)?;
                Ok(Some(DisplayUpdate::Ratio(ratio)))
            }
            None => Ok(None),
        },
    }
}

fn normalize_aliases(aliases: Option<&[String]>) -> Result<Vec<String>, MutationError> {
    let mut result: Vec<String> = Vec::new();

    for alias in aliases.unwrap_or_default() {
        let alias = alias.trim();
        if alias.is_empty() {
            continue;
        }
        if alias.len() > 120 {
            return Err(MutationError::Invalid(
                "each alias must be at most 120 characters".into(),
            ));
        }
        if !result.iter().any(|existing| existing == alias) {
            result.push(alias.to_string());
        }
    }

    Ok(result)
}
