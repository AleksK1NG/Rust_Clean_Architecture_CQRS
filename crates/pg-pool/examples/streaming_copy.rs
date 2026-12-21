//! Finish a COPY sink, stream a query and drain COPY output.
mod common;
#[path = "common/items.rs"]
mod items;
use bytes::Bytes;
use futures_util::{SinkExt, TryStreamExt};

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let mut conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    let tx = db_pool.begin(&mut conn).await?;
    let query_handle = tx.as_conn();

    // Send two correctly escaped text records and await server confirmation.
    let copy_sink = query_handle.copy_in("COPY pg_temp.demo_items (id, label) FROM STDIN").await?;
    let mut copy_sink = std::pin::pin!(copy_sink);

    copy_sink.send(Bytes::from_static(b"2\tsecond\n3\tthird\n")).await?;
    let inserted_row_count = copy_sink.finish().await?;
    anyhow::ensure!(inserted_row_count == 2);

    let list_items_statement = query_handle.prepare_cached("SELECT id FROM pg_temp.demo_items ORDER BY id").await?;
    let item_row_stream = query_handle.query_raw(&list_items_statement, &[]).await?;
    let mut item_row_stream = std::pin::pin!(item_row_stream);

    let mut item_count = 0;
    while let Some(item_row) = item_row_stream.try_next().await? {
        item_count += 1;
        anyhow::ensure!(item_row.try_get::<_, i32>(0)? == item_count);
    }

    // Count bytes without collecting all chunks.
    let copy_output_stream = query_handle
        .copy_out("COPY (SELECT id, label FROM pg_temp.demo_items ORDER BY id) TO STDOUT")
        .await?;
    let mut copy_output_stream = std::pin::pin!(copy_output_stream);

    let mut exported_byte_count = 0;
    while let Some(copy_chunk) = copy_output_stream.try_next().await? {
        exported_byte_count += copy_chunk.len();
    }

    anyhow::ensure!(item_count == 3 && exported_byte_count > 0);

    tx.commit().await?;

    anyhow::ensure!(items::label(&conn, 3).await? == "third");

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Streamed {item_count} rows and exported {exported_byte_count} bytes");
    }

    Ok(())
}
