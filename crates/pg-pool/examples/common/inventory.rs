//! A single checkout keeps these temporary tables visible across separate calls.
#[path = "config.rs"]
mod config;
use pg_pool::{DbError, DbExecutor, DbExecutorExt, DbPool, driver::error::SqlState};

pub const TAKE_ONE: &str = "UPDATE pg_temp.stock SET quantity = quantity - 1 WHERE item_id = $1 AND quantity > 0";
pub const RESERVE: &str = "INSERT INTO pg_temp.reservations (id, item_id) VALUES ($1, $2)";

/// Run against a direct, disposable PostgreSQL endpoint.
pub async fn pool() -> anyhow::Result<DbPool> {
    let mut settings = config::config()?;
    settings.max_connections = 1;

    let pool = DbPool::connect(&settings, env!("CARGO_BIN_NAME")).await?;

    pool.acquire()
        .await?
        .as_conn()
        .batch_execute(
            "CREATE TEMP TABLE stock(item_id INT PRIMARY KEY, quantity INT NOT NULL);
             CREATE TEMP TABLE reservations(id INT PRIMARY KEY CHECK(id > 0), item_id INT REFERENCES pg_temp.stock);",
        )
        .await?;

    Ok(pool)
}

/// First force a CHECK failure in the second repository. Then repeat with a valid ID.
pub async fn demonstrate(pool: &DbPool, style: &str, reserve: impl AsyncFn(i32, i32) -> anyhow::Result<()>) -> anyhow::Result<()> {
    pool.acquire()
        .await?
        .as_conn()
        .batch_execute("TRUNCATE pg_temp.reservations, pg_temp.stock; INSERT INTO pg_temp.stock VALUES (7, 1)")
        .await?;

    let failure = reserve(7, -1).await.err().ok_or_else(|| anyhow::anyhow!("the second insert must fail"))?;
    anyhow::ensure!(
        failure.downcast_ref::<DbError>().and_then(DbError::sql_state) == Some(&SqlState::CHECK_VIOLATION),
        "{failure:#}"
    );

    verify(pool, style, "rollback", 1, 0).await?;

    reserve(7, 1).await?;

    verify(pool, style, "commit", 0, 1).await
}

/// Read again after the transaction ends. The checkout must be available.
async fn verify(pool: &DbPool, style: &str, outcome: &str, quantity: i32, reservations: i64) -> anyhow::Result<()> {
    let conn = pool.acquire().await?;

    let row = conn
        .query_one(
            "SELECT quantity, (SELECT count(*) FROM pg_temp.reservations) FROM pg_temp.stock WHERE item_id = 7",
            &[],
        )
        .await?;

    anyhow::ensure!(row.try_get::<_, i32>(0)? == quantity);
    anyhow::ensure!(row.try_get::<_, i64>(1)? == reservations);

    #[expect(clippy::print_stderr, reason = "The example prints its verified result")]
    {
        eprintln!("{style} {outcome} | stock={quantity}, reservations={reservations}");
    }

    Ok(())
}
