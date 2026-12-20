use std::{net::SocketAddr, time::Duration};

use ashlar_pm::{
    auth::prune_expired_auth_records, config::AppConfig, create_app_with_state,
    outbound::process_due_deliveries, routes::recurring_rules::process_due_recurring_rules,
};
use tokio::net::TcpListener;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,ashlar_pm=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = match AppConfig::from_env() {
        Ok(cfg) => cfg,
        Err(err) => {
            tracing::error!(error = %err, "invalid configuration; refusing to start");
            std::process::exit(1);
        }
    };

    let (app, state) = match create_app_with_state(&config).await {
        Ok(res) => res,
        Err(err) => {
            tracing::error!(error = %err, "failed to initialize application");
            std::process::exit(1);
        }
    };

    let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);
    let worker_state = state.clone();
    let worker_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(2));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut auth_prune_interval = tokio::time::interval(Duration::from_secs(900));
        auth_prune_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut recurring_interval = tokio::time::interval(Duration::from_secs(60));
        recurring_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    tracing::info!("outbound delivery worker shutting down");
                    break;
                }
                _ = interval.tick() => {
                    if let Err(err) = process_due_deliveries(&worker_state).await {
                        tracing::error!(error = %err, "outbound delivery worker batch failed");
                    }
                }
                _ = recurring_interval.tick() => {
                    match process_due_recurring_rules(&worker_state).await {
                        Ok(count) if count > 0 => {
                            tracing::info!(processed = count, "processed due recurring task rules");
                        }
                        Ok(_) => {}
                        Err(err) => {
                            tracing::error!(error = %err, "recurring task worker batch failed");
                        }
                    }
                }
                _ = auth_prune_interval.tick() => {
                    match prune_expired_auth_records(&worker_state.db).await {
                        Ok((sessions_pruned, tokens_pruned)) if sessions_pruned > 0 || tokens_pruned > 0 => {
                            tracing::debug!(
                                sessions_pruned,
                                tokens_pruned,
                                "pruned expired auth records"
                            );
                        }
                        Ok(_) => {}
                        Err(err) => {
                            tracing::error!(error = %err, "auth record pruning failed");
                        }
                    }
                }
            }
        }
    });

    let addr = config.bind_addr();
    let listener = match TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(err) => {
            tracing::error!(error = %err, addr = %addr, "failed to bind listener");
            std::process::exit(1);
        }
    };

    tracing::info!(addr = %addr, "ashlar-pm listening");

    let serve_result = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await;

    let _ = shutdown_tx.send(true);
    let _ = worker_handle.await;

    if let Err(err) = serve_result {
        tracing::error!(error = %err, "server error");
        std::process::exit(1);
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
