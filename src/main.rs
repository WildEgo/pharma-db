use anyhow::Result;

#[tokio::main]
async fn main() -> Result<()> {
    pharma_db::app::run().await
}
