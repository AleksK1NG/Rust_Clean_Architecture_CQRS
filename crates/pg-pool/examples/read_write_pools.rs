//! Route reads explicitly and borrow raw deadpool transactions through DbExecutor.
#[path = "common/config.rs"]
mod config;
use pg_pool::{DbExecutor, DbPools, DbPoolsConfig, ReadConsistency};

async fn read_only(db_executor: &dyn DbExecutor) -> anyhow::Result<bool> {
    let query_handle = db_executor.as_conn();
    let read_only_statement = query_handle.prepare_cached("SELECT current_setting('transaction_read_only')::boolean").await?;

    let transaction_mode_row = query_handle.query_one(&read_only_statement, &[]).await?;

    Ok(transaction_mode_row.try_get(0)?)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let writer_config = config::config()?;
    let mut reader_config = writer_config.clone();

    // A single local server is enough to observe the transaction modes.
    if let Ok(reader_host) = std::env::var("PGREADHOST") {
        reader_config.host = reader_host;
    }

    if let Ok(reader_port) = std::env::var("PGREADPORT") {
        reader_config.port = reader_port.parse()?;
    }

    let db_pools = DbPools::new(
        &DbPoolsConfig {
            write: writer_config,
            read: reader_config,
        },
        "read_write_pools",
    )?;

    let mut writer_connection = db_pools.get_read_conn(ReadConsistency::Strong).await?;
    let tx = db_pools.begin_write(&mut writer_connection).await?;
    anyhow::ensure!(!read_only(&tx).await?);

    tx.commit().await?;

    let mut reader_connection = db_pools.get_read_conn(ReadConsistency::Eventual).await?;
    let tx = db_pools.begin_read(&mut reader_connection).await?;
    anyhow::ensure!(read_only(&tx).await?);

    tx.commit().await?;

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Strong used the writer, eventual opened a read-only transaction");
    }

    Ok(())
}
