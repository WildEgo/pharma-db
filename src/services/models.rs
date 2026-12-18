use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DbErr, FromQueryResult, Statement,
};

use crate::models::model::ModelResponse;

#[derive(Debug, FromQueryResult)]
struct ModelRow {
    id: String,
    name: String,
    description: String,
    parameters: String,
}

pub async fn list(db: &DatabaseConnection) -> Result<Vec<ModelResponse>, DbErr> {
    let sql = "SELECT id, name, description, parameters FROM models ORDER BY id ASC";
    let rows = db
        .query_all_raw(Statement::from_string(
            DatabaseBackend::Postgres,
            sql.to_owned(),
        ))
        .await?;

    let mut result = Vec::new();
    for row in rows {
        let m = ModelRow::from_query_result(&row, "")?;
        let parameters: Vec<String> = serde_json::from_str(&m.parameters).unwrap_or_default();
        result.push(ModelResponse {
            id: m.id,
            name: m.name,
            description: m.description,
            parameters,
        });
    }

    Ok(result)
}
