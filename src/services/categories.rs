use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DbErr, FromQueryResult, Statement,
};

use crate::models::category::CategoryResponse;

#[derive(Debug, FromQueryResult)]
struct CategoryRow {
    id: i64,
    slug: String,
    name: String,
    compounds_count: i64,
}

pub async fn list(db: &DatabaseConnection, locale: &str) -> Result<Vec<CategoryResponse>, DbErr> {
    let sql = r#"
        SELECT
            c.id,
            c.slug,
            COALESCE(
                (
                    SELECT cl.name
                    FROM category_locales cl
                    WHERE cl.category_id = c.id
                    ORDER BY CASE WHEN cl.locale = $1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS name,
            (SELECT COUNT(*) FROM compounds cp WHERE cp.category_id = c.id) AS compounds_count
        FROM categories c
        ORDER BY c.id ASC
    "#;

    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            sql,
            [locale.into()],
        ))
        .await?;

    let mut result = Vec::new();
    for row in rows {
        let cat = CategoryRow::from_query_result(&row, "")?;
        result.push(CategoryResponse {
            id: cat.id,
            slug: cat.slug,
            name: cat.name,
            compounds_count: cat.compounds_count,
        });
    }

    Ok(result)
}
