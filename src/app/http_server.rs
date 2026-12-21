//! Start the HTTP server and stop when you cancel the overall application signal.

use anyhow::Context;
use axum::Router;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use super::App;

impl App {
    /// Bind the listener before starting workers. A server error stops the service.
    ///
    /// Drain HTTP requests separately before waiting for background workers.
    pub(super) async fn start_http_server(&self, http_router: Router) -> anyhow::Result<JoinHandle<()>> {
        let http_address = self.app_config.http.addr;
        let http_listener = TcpListener::bind(http_address).await.with_context(|| format!("bind http listener on {http_address}"))?;

        let shutdown_token = self.shutdown.clone();

        Ok(tokio::spawn(async move {
            let serve_result = axum::serve(http_listener, http_router).with_graceful_shutdown(shutdown_token.clone().cancelled_owned()).await;

            if let Err(server_error) = serve_result {
                tracing::error!(error = %server_error, "http server failed");
                shutdown_token.cancel();
            }
        }))
    }
}
