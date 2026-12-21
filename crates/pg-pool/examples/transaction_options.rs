//! Set limits for a single transaction and inspect their effective values.
mod common;

use pg_pool::{DbExecutorExt, IsolationLevel, TransactionOptions};

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let pool = common::pool().await?;

    let settings = TransactionOptions::new()
        .isolation(IsolationLevel::RepeatableRead)
        .lock_timeout(std::time::Duration::from_millis(450))
        .statement_timeout(std::time::Duration::from_secs(2));

    pool.in_transaction_with(settings, async |tx| {
        let isolation: String = tx.query_scalar("SHOW transaction_isolation", &[]).await?;
        let lock_timeout: String = tx.query_scalar("SHOW lock_timeout", &[]).await?;

        anyhow::ensure!(isolation == "repeatable read");
        anyhow::ensure!(lock_timeout == "450ms");

        Ok::<_, anyhow::Error>(())
    })
    .await?;

    Ok(())
}
