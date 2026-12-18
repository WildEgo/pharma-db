use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DbErr, FromQueryResult, Statement,
    TransactionTrait, Value,
};

use crate::{
    models::{
        NameTranslations, PaginationMeta,
        compound::SortOrder,
        formulation::{
            CompoundReference, FormulationCreateRequest, FormulationDetails,
            FormulationQueryParams, FormulationResponse, FormulationSortField,
            FormulationUpdateRequest, ModelReference, PaginatedFormulations, ValueWithUnit,
        },
        source::SourceResponse,
    },
    services::{
        MutationError,
        sources::{list_for_formulation, list_for_formulations},
    },
    utils::{fts_query, validate_data_quality, validate_name},
};

#[derive(Debug, FromQueryResult)]
struct FormulationRow {
    id: i64,
    compound_id: i64,
    compound_name: String,
    category_name: String,
    formulation_name: Option<String>,
    half_life_days: Option<f64>,
    cmax: Option<f64>,
    tmax: Option<f64>,
    bioavailability: Option<f64>,
    model_name: Option<String>,
    model_version: Option<String>,
    data_quality: String,
}

pub async fn get_by_id(
    db: &DatabaseConnection,
    locale: &str,
    id: i64,
    include_sources: bool,
) -> Result<Option<FormulationResponse>, DbErr> {
    let sql = r#"
        SELECT
            f.id,
            f.compound_id,
            COALESCE(
                (
                    SELECT cl.name
                    FROM compound_locales cl
                    WHERE cl.compound_id = c.id
                    ORDER BY CASE WHEN cl.locale = $1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS compound_name,
            COALESCE(
                (
                    SELECT cat_l.name
                    FROM category_locales cat_l
                    WHERE cat_l.category_id = cat.id
                    ORDER BY CASE WHEN cat_l.locale = $1 THEN 0 ELSE 1 END, cat_l.id ASC
                    LIMIT 1
                ),
                cat.slug
            ) AS category_name,
            COALESCE(
                (
                    SELECT fl.name
                    FROM formulation_locales fl
                    WHERE fl.formulation_id = f.id
                    ORDER BY CASE WHEN fl.locale = $1 THEN 0 ELSE 1 END, fl.id ASC
                    LIMIT 1
                ),
                f.name
            ) AS formulation_name,
            f.half_life_days,
            f.c_max AS cmax,
            f.tmax,
            f.bioavailability,
            f.model_name,
            f.model_version,
            f.data_quality,
            COUNT(*) OVER () AS total
        FROM formulations f
        JOIN compounds c ON c.id = f.compound_id
        JOIN categories cat ON cat.id = c.category_id
        WHERE f.id = $2
        LIMIT 1
    "#;

    let row_opt = db
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            sql,
            [locale.into(), id.into()],
        ))
        .await?;

    let Some(row) = row_opt else {
        return Ok(None);
    };

    let f = FormulationRow::from_query_result(&row, "")?;

    let sources = if include_sources {
        list_for_formulation(db, f.id).await?
    } else {
        Vec::new()
    };

    Ok(Some(row_to_response(f, sources)))
}

pub async fn list_for_compound(
    db: &DatabaseConnection,
    locale: &str,
    compound_id: i64,
) -> Result<Vec<FormulationResponse>, DbErr> {
    let sql = r#"
        SELECT
            f.id,
            f.compound_id,
            COALESCE(
                (
                    SELECT cl.name
                    FROM compound_locales cl
                    WHERE cl.compound_id = c.id
                    ORDER BY CASE WHEN cl.locale = $1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS compound_name,
            COALESCE(
                (
                    SELECT cat_l.name
                    FROM category_locales cat_l
                    WHERE cat_l.category_id = cat.id
                    ORDER BY CASE WHEN cat_l.locale = $1 THEN 0 ELSE 1 END, cat_l.id ASC
                    LIMIT 1
                ),
                cat.slug
            ) AS category_name,
            COALESCE(
                (
                    SELECT fl.name
                    FROM formulation_locales fl
                    WHERE fl.formulation_id = f.id
                    ORDER BY CASE WHEN fl.locale = $1 THEN 0 ELSE 1 END, fl.id ASC
                    LIMIT 1
                ),
                f.name
            ) AS formulation_name,
            f.half_life_days,
            f.c_max AS cmax,
            f.tmax,
            f.bioavailability,
            f.model_name,
            f.model_version,
            f.data_quality
        FROM formulations f
        JOIN compounds c ON c.id = f.compound_id
        JOIN categories cat ON cat.id = c.category_id
        WHERE f.compound_id = $2
        ORDER BY f.id ASC
    "#;

    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            sql,
            [locale.into(), compound_id.into()],
        ))
        .await?;

    let mut result = Vec::new();
    for r in rows {
        let f = FormulationRow::from_query_result(&r, "")?;
        result.push(row_to_response(f, Vec::new()));
    }
    Ok(result)
}

pub async fn list(
    db: &DatabaseConnection,
    locale: &str,
    params: FormulationQueryParams,
) -> Result<PaginatedFormulations, DbErr> {
    let page = params.page.unwrap_or(1).max(1);
    let limit = params.limit.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * limit;

    let fts_match = params.search.as_deref().and_then(fts_query);

    let order_sql = match (
        params.sort.unwrap_or(FormulationSortField::Id),
        params.order.unwrap_or(SortOrder::Asc),
    ) {
        (FormulationSortField::Id, SortOrder::Asc) => "f.id ASC",
        (FormulationSortField::Id, SortOrder::Desc) => "f.id DESC",
        (FormulationSortField::Name, SortOrder::Asc) => "formulation_name ASC, f.id ASC",
        (FormulationSortField::Name, SortOrder::Desc) => "formulation_name DESC, f.id ASC",
        (FormulationSortField::Compound, SortOrder::Asc) => "compound_name ASC, f.id ASC",
        (FormulationSortField::Compound, SortOrder::Desc) => "compound_name DESC, f.id ASC",
        (FormulationSortField::HalfLife, SortOrder::Asc) => "f.half_life_days ASC, f.id ASC",
        (FormulationSortField::HalfLife, SortOrder::Desc) => "f.half_life_days DESC, f.id ASC",
        (FormulationSortField::Cmax, SortOrder::Asc) => "f.c_max ASC, f.id ASC",
        (FormulationSortField::Cmax, SortOrder::Desc) => "f.c_max DESC, f.id ASC",
        (FormulationSortField::Tmax, SortOrder::Asc) => "f.tmax ASC, f.id ASC",
        (FormulationSortField::Tmax, SortOrder::Desc) => "f.tmax DESC, f.id ASC",
        (FormulationSortField::Bioavailability, SortOrder::Asc) => {
            "f.bioavailability ASC, f.id ASC"
        }
        (FormulationSortField::Bioavailability, SortOrder::Desc) => {
            "f.bioavailability DESC, f.id ASC"
        }
    };

    let match_join = if let Some(ref expr) = fts_match {
        let escaped = expr.replace('\'', "''");
        format!(
            "JOIN (
                SELECT fl.formulation_id
                FROM formulation_locales fl
                WHERE to_tsvector('simple', immutable_unaccent(fl.name)) @@ to_tsquery('simple', immutable_unaccent('{escaped}'))
                UNION
                SELECT f.id as formulation_id
                FROM formulations f
                JOIN compound_locales cl ON cl.compound_id = f.compound_id
                WHERE to_tsvector('simple', immutable_unaccent(cl.name)) @@ to_tsquery('simple', immutable_unaccent('{escaped}'))
            ) matched ON matched.formulation_id = f.id",
        )
    } else {
        "".to_string()
    };

    // Filters are bound, never spliced into the SQL. The page query already
    // uses $1..$3 for locale/limit/offset, so filters start at $4, while the
    // fallback count query starts at $1.
    let mut count_filters: Vec<String> = Vec::new();
    let mut select_filters: Vec<String> = Vec::new();
    let mut filter_values: Vec<Value> = Vec::new();
    let mut bind = |clause: &str, value: Value| {
        filter_values.push(value);
        let count_placeholder = format!("${}", filter_values.len());
        let select_placeholder = format!("${}", filter_values.len() + 3);
        count_filters.push(clause.replace("{}", &count_placeholder));
        select_filters.push(clause.replace("{}", &select_placeholder));
    };

    if let Some(c_id) = params.compound_id {
        bind("f.compound_id = {}", c_id.into());
    }
    if let Some(ref cat) = params.category {
        if let Ok(cat_id) = cat.trim().parse::<i64>() {
            bind("cat.id = {}", cat_id.into());
        } else {
            bind(
                "(cat.slug = {} OR LOWER(cat.slug) = LOWER({}))",
                cat.as_str().into(),
            );
        }
    }
    if let Some(ref m) = params.model {
        bind("f.model_name ILIKE {}", format!("%{}%", m.trim()).into());
    }
    if let Some(hl_min) = params.half_life_gte {
        bind("f.half_life_days >= {}", hl_min.into());
    }
    if let Some(hl_max) = params.half_life_lte {
        bind("f.half_life_days <= {}", hl_max.into());
    }
    if let Some(bio_min) = params.bioavailability_gte {
        bind("f.bioavailability >= {}", bio_min.into());
    }
    if let Some(bio_max) = params.bioavailability_lte {
        bind("f.bioavailability <= {}", bio_max.into());
    }

    let count_where = if count_filters.is_empty() {
        "".to_string()
    } else {
        format!("AND {}", count_filters.join(" AND "))
    };
    let select_where = if select_filters.is_empty() {
        "".to_string()
    } else {
        format!("AND {}", select_filters.join(" AND "))
    };

    let count_sql = format!(
        "SELECT COUNT(DISTINCT f.id) as total
         FROM formulations f
         JOIN compounds c ON c.id = f.compound_id
         JOIN categories cat ON cat.id = c.category_id
         {match_join}
         WHERE 1=1 {count_where}"
    );

    let select_sql = format!(
        "SELECT
            f.id,
            f.compound_id,
            COALESCE(
                (
                    SELECT cl.name
                    FROM compound_locales cl
                    WHERE cl.compound_id = c.id
                    ORDER BY CASE WHEN cl.locale = $1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS compound_name,
            COALESCE(
                (
                    SELECT cat_l.name
                    FROM category_locales cat_l
                    WHERE cat_l.category_id = cat.id
                    ORDER BY CASE WHEN cat_l.locale = $1 THEN 0 ELSE 1 END, cat_l.id ASC
                    LIMIT 1
                ),
                cat.slug
            ) AS category_name,
            COALESCE(
                (
                    SELECT fl.name
                    FROM formulation_locales fl
                    WHERE fl.formulation_id = f.id
                    ORDER BY CASE WHEN fl.locale = $1 THEN 0 ELSE 1 END, fl.id ASC
                    LIMIT 1
                ),
                f.name
            ) AS formulation_name,
            f.half_life_days,
            f.c_max AS cmax,
            f.tmax,
            f.bioavailability,
            f.model_name,
            f.model_version,
            f.data_quality
        FROM formulations f
        JOIN compounds c ON c.id = f.compound_id
        JOIN categories cat ON cat.id = c.category_id
        {match_join}
        WHERE 1=1 {select_where}
        ORDER BY {order_sql}
        LIMIT $2 OFFSET $3"
    );

    let mut select_values: Vec<Value> = vec![locale.into(), limit.into(), offset.into()];
    select_values.extend(filter_values.iter().cloned());

    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            select_sql,
            select_values,
        ))
        .await?;

    let include_sources = params.include_sources.unwrap_or(false);
    let mut formulations = Vec::with_capacity(rows.len());
    let mut total = None;
    for row in rows {
        total = total.or_else(|| row.try_get("", "total").ok());
        formulations.push(FormulationRow::from_query_result(&row, "")?);
    }

    // `COUNT(*) OVER ()` carries the total on every returned row; the count
    // query only runs when the requested page is past the end.
    let total = match total {
        Some(total) => total,
        None => db
            .query_one_raw(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                count_sql,
                filter_values,
            ))
            .await?
            .ok_or_else(|| DbErr::RecordNotFound("formulation count".into()))?
            .try_get("", "total")?,
    };

    let mut sources = if include_sources {
        let ids = formulations.iter().map(|f| f.id).collect::<Vec<_>>();
        list_for_formulations(db, &ids).await?
    } else {
        std::collections::HashMap::new()
    };

    let mut data: Vec<FormulationResponse> = formulations
        .into_iter()
        .map(|f| {
            let sources = sources.remove(&f.id).unwrap_or_default();
            row_to_response(f, sources)
        })
        .collect();

    if params.translations.is_some() {
        attach_formulation_names(db, &mut data).await?;
    }

    Ok(PaginatedFormulations {
        data,
        pagination: PaginationMeta::new(total, page, limit),
    })
}

/// Embeds every stored name of the listed formulations.
async fn attach_formulation_names(
    db: &DatabaseConnection,
    rows: &mut [FormulationResponse],
) -> Result<(), DbErr> {
    let ids = rows.iter().map(|row| row.id).collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(());
    }

    let placeholders = (1..=ids.len())
        .map(|index| format!("${index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT formulation_id, locale, name FROM formulation_locales \
         WHERE formulation_id IN ({placeholders})"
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
        let id: i64 = row.try_get("", "formulation_id")?;
        let locale: String = row.try_get("", "locale")?;
        let name: String = row.try_get("", "name")?;
        translations.entry(id).or_default().insert(locale, name);
    }

    for row in rows {
        row.translations = translations.remove(&row.id);
    }

    Ok(())
}

pub async fn create(
    db: &DatabaseConnection,
    locale: &str,
    req: FormulationCreateRequest,
) -> Result<FormulationResponse, MutationError> {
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
    validate_metrics(req.half_life_days, req.cmax, req.tmax, req.bioavailability)?;
    let data_quality = match req.data_quality.as_deref() {
        Some(raw) => validate_data_quality(raw).map_err(MutationError::Invalid)?,
        None => "unverified".to_string(),
    };
    let model_name = clean_text(req.model_name);
    let model_version = clean_text(req.model_version);
    let multiplier_used = clean_text(req.multiplier_used);
    let notes = clean_text(req.notes);

    let tx = db.begin().await?;

    if !compound_exists(&tx, req.compound_id).await? {
        return Err(MutationError::Invalid(format!(
            "Compound {} not found",
            req.compound_id
        )));
    }

    let inserted = tx
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO formulations
                (compound_id, name, half_life_days, c_max, tmax, bioavailability,
                 model_name, model_version, multiplier_used, data_quality, notes)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
             RETURNING id",
            [
                req.compound_id.into(),
                names.first().map(|(_, text)| text.clone()).into(),
                req.half_life_days.into(),
                req.cmax.into(),
                req.tmax.into(),
                req.bioavailability.into(),
                model_name.into(),
                model_version.into(),
                multiplier_used.into(),
                data_quality.into(),
                notes.into(),
            ],
        ))
        .await?
        .ok_or_else(|| DbErr::Custom("INSERT formulations did not return id".into()))?;
    let id: i64 = inserted.try_get("", "id")?;

    for (name_locale, name) in &names {
        upsert_locale(&tx, id, name_locale, name).await?;
    }
    tx.commit().await?;

    get_by_id(db, locale, id, false)
        .await?
        .ok_or_else(|| MutationError::NotFound(format!("Formulation {id} not found")))
}

pub async fn update(
    db: &DatabaseConnection,
    locale: &str,
    id: i64,
    req: FormulationUpdateRequest,
) -> Result<FormulationResponse, MutationError> {
    if !formulation_exists(db, id).await? {
        return Err(MutationError::NotFound(format!(
            "Formulation {id} not found"
        )));
    }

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
    let model_name = validate_optional_text(req.model_name, "model_name")?;
    let model_version = validate_optional_text(req.model_version, "model_version")?;
    let multiplier_used = validate_optional_text(req.multiplier_used, "multiplier_used")?;
    let notes = validate_optional_text(req.notes, "notes")?;
    validate_metrics(
        req.half_life_days.flatten(),
        req.cmax.flatten(),
        req.tmax.flatten(),
        req.bioavailability.flatten(),
    )?;
    let data_quality = match req.data_quality.as_deref() {
        Some(raw) => Some(validate_data_quality(raw).map_err(MutationError::Invalid)?),
        None => None,
    };

    let mut sets: Vec<String> = Vec::new();
    let mut values: Vec<Value> = Vec::new();

    if let Some(compound_id) = req.compound_id {
        if !compound_exists(db, compound_id).await? {
            return Err(MutationError::Invalid(format!(
                "Compound {compound_id} not found"
            )));
        }
        values.push(compound_id.into());
        sets.push(format!("compound_id = ?{}", values.len()));
    }

    let names_for_locale = names.clone();
    push_set(
        &mut sets,
        &mut values,
        "name",
        names.first().map(|(_, text)| Some(text.clone())),
    );
    push_set(&mut sets, &mut values, "half_life_days", req.half_life_days);
    push_set(&mut sets, &mut values, "c_max", req.cmax);
    push_set(&mut sets, &mut values, "tmax", req.tmax);
    push_set(
        &mut sets,
        &mut values,
        "bioavailability",
        req.bioavailability,
    );
    push_set(&mut sets, &mut values, "model_name", model_name);
    push_set(&mut sets, &mut values, "model_version", model_version);
    push_set(&mut sets, &mut values, "multiplier_used", multiplier_used);
    push_set(&mut sets, &mut values, "notes", notes);
    if let Some(data_quality) = data_quality {
        values.push(data_quality.into());
        sets.push(format!("data_quality = ${}", values.len()));
    }

    let tx = db.begin().await?;

    if !sets.is_empty() {
        values.push(id.into());
        let sql = format!(
            "UPDATE formulations SET {} WHERE id = ${}",
            sets.join(", "),
            values.len()
        );
        tx.execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            sql,
            values,
        ))
        .await?;
    }

    for (name_locale, name) in &names_for_locale {
        upsert_locale(&tx, id, name_locale, name).await?;
    }

    tx.commit().await?;

    get_by_id(db, locale, id, false)
        .await?
        .ok_or_else(|| MutationError::NotFound(format!("Formulation {id} not found")))
}

pub async fn delete(db: &DatabaseConnection, id: i64) -> Result<(), MutationError> {
    let tx = db.begin().await?;

    let deleted = tx
        .execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "DELETE FROM formulations WHERE id = $1",
            [id.into()],
        ))
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(MutationError::NotFound(format!(
            "Formulation {id} not found"
        )));
    }

    tx.commit().await?;

    Ok(())
}

fn validate_metrics(
    half_life: Option<f64>,
    cmax: Option<f64>,
    tmax: Option<f64>,
    bioavailability: Option<f64>,
) -> Result<(), MutationError> {
    if let Some(value) = half_life
        && (!value.is_finite() || value <= 0.0)
    {
        return Err(MutationError::Invalid(
            "half_life_days must be a positive number".into(),
        ));
    }
    for (field, value) in [("cmax", cmax), ("tmax", tmax)] {
        if let Some(value) = value
            && (!value.is_finite() || value < 0.0)
        {
            return Err(MutationError::Invalid(format!(
                "{field} must be zero or greater"
            )));
        }
    }
    if let Some(value) = bioavailability
        && (!value.is_finite() || !(0.0..=1.0).contains(&value))
    {
        return Err(MutationError::Invalid(
            "bioavailability must be between 0 and 1".into(),
        ));
    }
    Ok(())
}

fn validate_optional_text(
    field: Option<Option<String>>,
    column: &str,
) -> Result<Option<Option<String>>, MutationError> {
    match field {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(Some(None));
            }
            if trimmed.len() > 500 {
                return Err(MutationError::Invalid(format!(
                    "{column} must be at most 500 characters"
                )));
            }
            Ok(Some(Some(trimmed.to_string())))
        }
    }
}

fn clean_text(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn push_set<T: Into<Value>>(
    sets: &mut Vec<String>,
    values: &mut Vec<Value>,
    column: &str,
    field: Option<Option<T>>,
) {
    match field {
        None => {}
        Some(None) => sets.push(format!("{column} = NULL")),
        Some(Some(value)) => {
            values.push(value.into());
            sets.push(format!("{column} = ${}", values.len()));
        }
    }
}

/// Whether a formulation exists, without loading it or its sources.
pub async fn exists(db: &DatabaseConnection, id: i64) -> Result<bool, DbErr> {
    formulation_exists(db, id).await
}

async fn formulation_exists<C: ConnectionTrait>(conn: &C, id: i64) -> Result<bool, DbErr> {
    let row = conn
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT 1 FROM formulations WHERE id = $1",
            [id.into()],
        ))
        .await?;
    Ok(row.is_some())
}

async fn compound_exists<C: ConnectionTrait>(conn: &C, id: i64) -> Result<bool, DbErr> {
    let row = conn
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT 1 FROM compounds WHERE id = $1",
            [id.into()],
        ))
        .await?;
    Ok(row.is_some())
}

async fn upsert_locale<C: ConnectionTrait>(
    conn: &C,
    formulation_id: i64,
    locale: &str,
    name: &str,
) -> Result<(), DbErr> {
    conn.execute_raw(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "INSERT INTO formulation_locales (formulation_id, locale, name) VALUES ($1, $2, $3)
         ON CONFLICT(formulation_id, locale) DO UPDATE SET name = excluded.name",
        [formulation_id.into(), locale.into(), name.into()],
    ))
    .await?;
    Ok(())
}

fn row_to_response(f: FormulationRow, sources: Vec<SourceResponse>) -> FormulationResponse {
    FormulationResponse {
        id: f.id,
        compound: CompoundReference {
            id: f.compound_id,
            name: f.compound_name,
            category: f.category_name,
        },
        formulation: FormulationDetails {
            name: f.formulation_name,
            half_life: ValueWithUnit {
                value: f.half_life_days,
                unit: f.half_life_days.map(|_| "days".to_string()),
            },
            cmax: ValueWithUnit {
                value: f.cmax,
                unit: None,
            },
            tmax: ValueWithUnit {
                value: f.tmax,
                unit: None,
            },
            bioavailability: f.bioavailability,
        },
        model: ModelReference {
            name: f.model_name,
            version: f.model_version,
        },
        data_quality: f.data_quality,
        sources,
        translations: None,
    }
}
