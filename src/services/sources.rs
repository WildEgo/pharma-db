use std::collections::HashMap;

use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DbErr, FromQueryResult, Statement, Value,
};

use crate::{
    models::{
        PaginationMeta,
        source::{PaginatedSources, SourceQueryParams, SourceResponse},
    },
    utils::fts_query,
};

#[derive(Debug, FromQueryResult)]
struct SourceRow {
    id: i64,
    url: Option<String>,
    title: String,
    notes: Option<String>,
    source_type: String,
}

#[derive(Debug, FromQueryResult)]
struct FormulationSourceRow {
    formulation_id: i64,
    id: i64,
    url: Option<String>,
    title: String,
    notes: Option<String>,
    source_type: String,
}

pub async fn list(
    db: &DatabaseConnection,
    params: SourceQueryParams,
) -> Result<PaginatedSources, DbErr> {
    let page = params.page.unwrap_or(1).max(1);
    let limit = params.limit.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * limit;

    let fts_match = params.search.as_deref().and_then(fts_query);

    let (items, total) = match (fts_match, params.formulation_id) {
        (Some(match_expr), Some(form_id)) => {
            let sql_count = r#"
                SELECT COUNT(*) as count
                FROM sources s
                JOIN formulation_sources fs ON fs.source_id = s.id
                WHERE fs.formulation_id = $1
                  AND to_tsvector('simple', immutable_unaccent(s.title || ' ' || COALESCE(s.notes, '')))
                      @@ to_tsquery('simple', immutable_unaccent($2))
            "#;
            let count_row = db
                .query_one_raw(Statement::from_sql_and_values(
                    DatabaseBackend::Postgres,
                    sql_count,
                    [form_id.into(), match_expr.clone().into()],
                ))
                .await?
                .ok_or_else(|| DbErr::RecordNotFound("source count".into()))?;
            let count: i64 = count_row.try_get("", "count")?;

            let sql = r#"
                SELECT s.id, s.url, s.title, s.notes, s.source_type
                FROM sources s
                JOIN formulation_sources fs ON fs.source_id = s.id
                WHERE fs.formulation_id = $1
                  AND to_tsvector('simple', immutable_unaccent(s.title || ' ' || COALESCE(s.notes, '')))
                      @@ to_tsquery('simple', immutable_unaccent($2))
                ORDER BY s.id ASC
                LIMIT $3 OFFSET $4
            "#;
            let rows = db
                .query_all_raw(Statement::from_sql_and_values(
                    DatabaseBackend::Postgres,
                    sql,
                    [
                        form_id.into(),
                        match_expr.into(),
                        limit.into(),
                        offset.into(),
                    ],
                ))
                .await?;

            let mut list = Vec::new();
            for r in rows {
                let row = SourceRow::from_query_result(&r, "")?;
                list.push(to_response(row));
            }
            (list, count)
        }
        (Some(match_expr), None) => {
            let sql_count = r#"
                SELECT COUNT(*) as count
                FROM sources s
                WHERE to_tsvector('simple', immutable_unaccent(s.title || ' ' || COALESCE(s.notes, '')))
                      @@ to_tsquery('simple', immutable_unaccent($1))
            "#;
            let count_row = db
                .query_one_raw(Statement::from_sql_and_values(
                    DatabaseBackend::Postgres,
                    sql_count,
                    [match_expr.clone().into()],
                ))
                .await?
                .ok_or_else(|| DbErr::RecordNotFound("source count".into()))?;
            let count: i64 = count_row.try_get("", "count")?;

            let sql = r#"
                SELECT s.id, s.url, s.title, s.notes, s.source_type
                FROM sources s
                WHERE to_tsvector('simple', immutable_unaccent(s.title || ' ' || COALESCE(s.notes, '')))
                      @@ to_tsquery('simple', immutable_unaccent($1))
                ORDER BY s.id ASC
                LIMIT $2 OFFSET $3
            "#;
            let rows = db
                .query_all_raw(Statement::from_sql_and_values(
                    DatabaseBackend::Postgres,
                    sql,
                    [match_expr.into(), limit.into(), offset.into()],
                ))
                .await?;

            let mut list = Vec::new();
            for r in rows {
                let row = SourceRow::from_query_result(&r, "")?;
                list.push(to_response(row));
            }
            (list, count)
        }
        (None, Some(form_id)) => {
            let sql_count = r#"
                SELECT COUNT(*) as count
                FROM sources s
                JOIN formulation_sources fs ON fs.source_id = s.id
                WHERE fs.formulation_id = $1
            "#;
            let count_row = db
                .query_one_raw(Statement::from_sql_and_values(
                    DatabaseBackend::Postgres,
                    sql_count,
                    [form_id.into()],
                ))
                .await?
                .ok_or_else(|| DbErr::RecordNotFound("source count".into()))?;
            let count: i64 = count_row.try_get("", "count")?;

            let sql = r#"
                SELECT s.id, s.url, s.title, s.notes, s.source_type
                FROM sources s
                JOIN formulation_sources fs ON fs.source_id = s.id
                WHERE fs.formulation_id = $1
                ORDER BY s.id ASC
                LIMIT $2 OFFSET $3
            "#;
            let rows = db
                .query_all_raw(Statement::from_sql_and_values(
                    DatabaseBackend::Postgres,
                    sql,
                    [form_id.into(), limit.into(), offset.into()],
                ))
                .await?;

            let mut list = Vec::new();
            for r in rows {
                let row = SourceRow::from_query_result(&r, "")?;
                list.push(to_response(row));
            }
            (list, count)
        }
        (None, None) => {
            let sql_count = "SELECT COUNT(*) as count FROM sources";
            let count_row = db
                .query_one_raw(Statement::from_string(
                    DatabaseBackend::Postgres,
                    sql_count.to_owned(),
                ))
                .await?
                .ok_or_else(|| DbErr::RecordNotFound("source count".into()))?;
            let count: i64 = count_row.try_get("", "count")?;

            let sql = r#"
                SELECT s.id, s.url, s.title, s.notes, s.source_type
                FROM sources s
                ORDER BY s.id ASC
                LIMIT $1 OFFSET $2
            "#;
            let rows = db
                .query_all_raw(Statement::from_sql_and_values(
                    DatabaseBackend::Postgres,
                    sql,
                    [limit.into(), offset.into()],
                ))
                .await?;

            let mut list = Vec::new();
            for r in rows {
                let row = SourceRow::from_query_result(&r, "")?;
                list.push(to_response(row));
            }
            (list, count)
        }
    };

    Ok(PaginatedSources {
        data: items,
        pagination: PaginationMeta::new(total, page, limit),
    })
}

pub async fn list_for_formulation(
    db: &DatabaseConnection,
    formulation_id: i64,
) -> Result<Vec<SourceResponse>, DbErr> {
    let sql = r#"
        SELECT s.id, s.url, s.title, COALESCE(fs.notes, s.notes) as notes, s.source_type
        FROM sources s
        JOIN formulation_sources fs ON fs.source_id = s.id
        WHERE fs.formulation_id = $1
        ORDER BY s.id ASC
    "#;

    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            sql,
            [formulation_id.into()],
        ))
        .await?;

    let mut result = Vec::new();
    for r in rows {
        let row = SourceRow::from_query_result(&r, "")?;
        result.push(to_response(row));
    }
    Ok(result)
}

/// Every source for the given formulations, grouped by formulation id.
pub async fn list_for_formulations(
    db: &DatabaseConnection,
    formulation_ids: &[i64],
) -> Result<HashMap<i64, Vec<SourceResponse>>, DbErr> {
    let mut result: HashMap<i64, Vec<SourceResponse>> = HashMap::new();
    if formulation_ids.is_empty() {
        return Ok(result);
    }

    let placeholders = (1..=formulation_ids.len())
        .map(|index| format!("${index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let values = formulation_ids
        .iter()
        .map(|id| Value::from(*id))
        .collect::<Vec<_>>();
    let sql = format!(
        "SELECT
            fs.formulation_id,
            s.id,
            s.url,
            s.title,
            COALESCE(fs.notes, s.notes) AS notes,
            s.source_type
        FROM sources s
        JOIN formulation_sources fs ON fs.source_id = s.id
        WHERE fs.formulation_id IN ({placeholders})
        ORDER BY fs.formulation_id ASC, s.id ASC"
    );

    for row in db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            sql,
            values,
        ))
        .await?
    {
        let row = FormulationSourceRow::from_query_result(&row, "")?;
        result
            .entry(row.formulation_id)
            .or_default()
            .push(SourceResponse {
                id: row.id,
                url: row.url,
                title: row.title,
                notes: row.notes,
                source_type: row.source_type,
            });
    }

    Ok(result)
}

fn to_response(row: SourceRow) -> SourceResponse {
    SourceResponse {
        id: row.id,
        url: row.url,
        title: row.title,
        notes: row.notes,
        source_type: row.source_type,
    }
}
