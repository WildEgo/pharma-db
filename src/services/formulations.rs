use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DbErr, FromQueryResult, Statement,
};

use crate::{
    models::{
        PaginationMeta,
        compound::SortOrder,
        formulation::{
            CompoundReference, FormulationDetails, FormulationQueryParams, FormulationResponse,
            FormulationSortField, ModelReference, PaginatedFormulations, ValueWithUnit,
        },
        source::SourceResponse,
    },
    services::sources::list_for_formulation,
    utils::fts_query,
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
                    ORDER BY CASE WHEN cl.locale = ?1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS compound_name,
            COALESCE(
                (
                    SELECT cat_l.name
                    FROM category_locales cat_l
                    WHERE cat_l.category_id = cat.id
                    ORDER BY CASE WHEN cat_l.locale = ?1 THEN 0 ELSE 1 END, cat_l.id ASC
                    LIMIT 1
                ),
                cat.slug
            ) AS category_name,
            COALESCE(
                (
                    SELECT fl.name
                    FROM formulation_locales fl
                    WHERE fl.formulation_id = f.id
                    ORDER BY CASE WHEN fl.locale = ?1 THEN 0 ELSE 1 END, fl.id ASC
                    LIMIT 1
                ),
                f.name
            ) AS formulation_name,
            f.half_life_days,
            f.cmax,
            f.tmax,
            f.bioavailability,
            f.model_name,
            f.model_version,
            f.data_quality
        FROM formulations f
        JOIN compounds c ON c.id = f.compound_id
        JOIN categories cat ON cat.id = c.category_id
        WHERE f.id = ?2
        LIMIT 1
    "#;

    let row_opt = db
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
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
                    ORDER BY CASE WHEN cl.locale = ?1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS compound_name,
            COALESCE(
                (
                    SELECT cat_l.name
                    FROM category_locales cat_l
                    WHERE cat_l.category_id = cat.id
                    ORDER BY CASE WHEN cat_l.locale = ?1 THEN 0 ELSE 1 END, cat_l.id ASC
                    LIMIT 1
                ),
                cat.slug
            ) AS category_name,
            COALESCE(
                (
                    SELECT fl.name
                    FROM formulation_locales fl
                    WHERE fl.formulation_id = f.id
                    ORDER BY CASE WHEN fl.locale = ?1 THEN 0 ELSE 1 END, fl.id ASC
                    LIMIT 1
                ),
                f.name
            ) AS formulation_name,
            f.half_life_days,
            f.cmax,
            f.tmax,
            f.bioavailability,
            f.model_name,
            f.model_version,
            f.data_quality
        FROM formulations f
        JOIN compounds c ON c.id = f.compound_id
        JOIN categories cat ON cat.id = c.category_id
        WHERE f.compound_id = ?2
        ORDER BY f.id ASC
    "#;

    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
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
        (FormulationSortField::Cmax, SortOrder::Asc) => "f.cmax ASC, f.id ASC",
        (FormulationSortField::Cmax, SortOrder::Desc) => "f.cmax DESC, f.id ASC",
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
        format!(
            "JOIN (
                SELECT fl.formulation_id
                FROM formulation_locales fl
                JOIN formulation_locales_fts fts ON fts.rowid = fl.id
                WHERE formulation_locales_fts MATCH '{0}'
                UNION
                SELECT f.id as formulation_id
                FROM formulations f
                JOIN compound_locales cl ON cl.compound_id = f.compound_id
                JOIN compound_locales_fts fts ON fts.rowid = cl.id
                WHERE compound_locales_fts MATCH '{0}'
            ) matched ON matched.formulation_id = f.id",
            expr.replace('\'', "''")
        )
    } else {
        "".to_string()
    };

    let mut filters = Vec::new();
    if let Some(c_id) = params.compound_id {
        filters.push(format!("f.compound_id = {c_id}"));
    }
    if let Some(ref cat) = params.category {
        let cat_esc = cat.replace('\'', "''");
        filters.push(format!("(cat.slug = '{cat_esc}' OR cat.id = '{cat_esc}')"));
    }
    if let Some(ref m) = params.model {
        let m_esc = m.replace('\'', "''");
        filters.push(format!("f.model_name LIKE '%{m_esc}%'"));
    }
    if let Some(hl_min) = params.half_life_gte {
        filters.push(format!("f.half_life_days >= {hl_min}"));
    }
    if let Some(hl_max) = params.half_life_lte {
        filters.push(format!("f.half_life_days <= {hl_max}"));
    }
    if let Some(bio_min) = params.bioavailability_gte {
        filters.push(format!("f.bioavailability >= {bio_min}"));
    }
    if let Some(bio_max) = params.bioavailability_lte {
        filters.push(format!("f.bioavailability <= {bio_max}"));
    }

    let where_clause = if filters.is_empty() {
        "".to_string()
    } else {
        format!("AND {}", filters.join(" AND "))
    };

    let count_sql = format!(
        "SELECT COUNT(DISTINCT f.id) as total
         FROM formulations f
         JOIN compounds c ON c.id = f.compound_id
         JOIN categories cat ON cat.id = c.category_id
         {match_join}
         WHERE 1=1 {where_clause}"
    );

    let count_row = db
        .query_one_raw(Statement::from_string(DatabaseBackend::Sqlite, count_sql))
        .await?
        .unwrap();
    let total: i64 = count_row.try_get("", "total")?;

    let select_sql = format!(
        "SELECT
            f.id,
            f.compound_id,
            COALESCE(
                (
                    SELECT cl.name
                    FROM compound_locales cl
                    WHERE cl.compound_id = c.id
                    ORDER BY CASE WHEN cl.locale = ?1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS compound_name,
            COALESCE(
                (
                    SELECT cat_l.name
                    FROM category_locales cat_l
                    WHERE cat_l.category_id = cat.id
                    ORDER BY CASE WHEN cat_l.locale = ?1 THEN 0 ELSE 1 END, cat_l.id ASC
                    LIMIT 1
                ),
                cat.slug
            ) AS category_name,
            COALESCE(
                (
                    SELECT fl.name
                    FROM formulation_locales fl
                    WHERE fl.formulation_id = f.id
                    ORDER BY CASE WHEN fl.locale = ?1 THEN 0 ELSE 1 END, fl.id ASC
                    LIMIT 1
                ),
                f.name
            ) AS formulation_name,
            f.half_life_days,
            f.cmax,
            f.tmax,
            f.bioavailability,
            f.model_name,
            f.model_version,
            f.data_quality
        FROM formulations f
        JOIN compounds c ON c.id = f.compound_id
        JOIN categories cat ON cat.id = c.category_id
        {match_join}
        WHERE 1=1 {where_clause}
        ORDER BY {order_sql}
        LIMIT ?2 OFFSET ?3"
    );

    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
            select_sql,
            [locale.into(), limit.into(), offset.into()],
        ))
        .await?;

    let include_sources = params.include_sources.unwrap_or(false);
    let mut data = Vec::new();
    for r in rows {
        let f = FormulationRow::from_query_result(&r, "")?;
        let sources = if include_sources {
            list_for_formulation(db, f.id).await?
        } else {
            Vec::new()
        };
        data.push(row_to_response(f, sources));
    }

    Ok(PaginatedFormulations {
        data,
        pagination: PaginationMeta::new(total, page, limit),
    })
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
    }
}
