use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DbErr, FromQueryResult, Statement,
};

use crate::{
    models::{
        PaginationMeta,
        compound::{
            CompoundDetail, CompoundQueryParams, CompoundSortField, CompoundSummary,
            FormulationBrief, PaginatedCompounds, SortOrder,
        },
    },
    utils::fts_query,
};

#[derive(Debug, FromQueryResult)]
struct CompoundRow {
    id: i64,
    slug: String,
    name: String,
    category: String,
    formulations_count: i64,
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
        let snippet = format!(
            "JOIN (
                SELECT compound_id FROM compound_locales cl JOIN compound_locales_fts fts ON fts.rowid = cl.id WHERE compound_locales_fts MATCH '{0}'
                UNION
                SELECT compound_id FROM compound_aliases ca JOIN compound_aliases_fts fts ON fts.rowid = ca.id WHERE compound_aliases_fts MATCH '{0}'
            ) matched ON matched.compound_id = c.id",
            expr.replace('\'', "''")
        );
        (snippet, "")
    } else {
        ("".to_string(), "")
    };

    let cat_filter = if let Some(ref cat) = params.category {
        let cat_esc = cat.replace('\'', "''");
        format!(
            "AND (cat.slug = '{cat_esc}' OR LOWER(cat.slug) = LOWER('{cat_esc}') OR cat.id = '{cat_esc}')"
        )
    } else {
        "".to_string()
    };

    let count_sql = format!(
        "SELECT COUNT(DISTINCT c.id) as total
         FROM compounds c
         JOIN categories cat ON cat.id = c.category_id
         {match_join}
         WHERE 1=1 {match_where} {cat_filter}"
    );

    let count_row = db
        .query_one_raw(Statement::from_string(DatabaseBackend::Sqlite, count_sql))
        .await?
        .unwrap();
    let total: i64 = count_row.try_get("", "total")?;

    let select_sql = format!(
        "SELECT
            c.id,
            c.slug,
            COALESCE(
                (
                    SELECT cl.name
                    FROM compound_locales cl
                    WHERE cl.compound_id = c.id
                    ORDER BY CASE WHEN cl.locale = ?1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS name,
            COALESCE(
                (
                    SELECT cat_l.name
                    FROM category_locales cat_l
                    WHERE cat_l.category_id = cat.id
                    ORDER BY CASE WHEN cat_l.locale = ?1 THEN 0 ELSE 1 END, cat_l.id ASC
                    LIMIT 1
                ),
                cat.slug
            ) AS category,
            (SELECT COUNT(*) FROM formulations f WHERE f.compound_id = c.id) AS formulations_count
        FROM compounds c
        JOIN categories cat ON cat.id = c.category_id
        {match_join}
        WHERE 1=1 {match_where} {cat_filter}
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

    let mut compound_ids = Vec::new();
    let mut compounds = Vec::new();
    for r in rows {
        let row = CompoundRow::from_query_result(&r, "")?;
        compound_ids.push(row.id);
        compounds.push(row);
    }

    // Fetch aliases in bulk
    let mut aliases_map: std::collections::HashMap<i64, Vec<String>> =
        std::collections::HashMap::new();
    if !compound_ids.is_empty() {
        let ids_str = compound_ids
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let aliases_sql = format!(
            "SELECT compound_id, alias FROM compound_aliases WHERE compound_id IN ({ids_str}) ORDER BY id ASC"
        );
        let a_rows = db
            .query_all_raw(Statement::from_string(DatabaseBackend::Sqlite, aliases_sql))
            .await?;
        for ar in a_rows {
            let row = AliasRow::from_query_result(&ar, "")?;
            aliases_map
                .entry(row.compound_id)
                .or_default()
                .push(row.alias);
        }
    }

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
            }
        })
        .collect();

    Ok(PaginatedCompounds {
        data,
        pagination: PaginationMeta::new(total, page, limit),
    })
}

pub async fn get_by_id(
    db: &DatabaseConnection,
    locale: &str,
    id_or_slug: &str,
) -> Result<Option<CompoundDetail>, DbErr> {
    let is_numeric = id_or_slug.chars().all(|c| c.is_ascii_digit());
    let where_clause = if is_numeric {
        format!("c.id = {id_or_slug}")
    } else {
        format!("c.slug = '{}'", id_or_slug.replace('\'', "''"))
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
                    ORDER BY CASE WHEN cl.locale = ?1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS name,
            COALESCE(
                (
                    SELECT cat_l.name
                    FROM category_locales cat_l
                    WHERE cat_l.category_id = cat.id
                    ORDER BY CASE WHEN cat_l.locale = ?1 THEN 0 ELSE 1 END, cat_l.id ASC
                    LIMIT 1
                ),
                cat.slug
            ) AS category,
            0 as formulations_count
        FROM compounds c
        JOIN categories cat ON cat.id = c.category_id
        WHERE {where_clause}
        LIMIT 1"
    );

    let row_opt = db
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
            sql,
            [locale.into()],
        ))
        .await?;

    let Some(row) = row_opt else {
        return Ok(None);
    };

    let c = CompoundRow::from_query_result(&row, "")?;

    // Fetch aliases
    let aliases_sql = format!(
        "SELECT alias FROM compound_aliases WHERE compound_id = {} ORDER BY id ASC",
        c.id
    );
    let alias_rows = db
        .query_all_raw(Statement::from_string(DatabaseBackend::Sqlite, aliases_sql))
        .await?;
    let aliases: Vec<String> = alias_rows
        .into_iter()
        .map(|r| r.try_get("", "alias").unwrap())
        .collect();

    // Fetch formulations brief
    let form_sql = format!(
        "SELECT
            f.id,
            COALESCE(
                (
                    SELECT fl.name
                    FROM formulation_locales fl
                    WHERE fl.formulation_id = f.id
                    ORDER BY CASE WHEN fl.locale = ?1 THEN 0 ELSE 1 END, fl.id ASC
                    LIMIT 1
                ),
                f.name
            ) AS name,
            f.half_life_days,
            f.cmax,
            f.tmax,
            f.bioavailability,
            f.model_name,
            f.data_quality
        FROM formulations f
        WHERE f.compound_id = {}
        ORDER BY f.id ASC",
        c.id
    );

    let form_rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
            form_sql,
            [locale.into()],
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
        formulations,
    }))
}
