use super::*;
use axum::{
    extract::DefaultBodyLimit,
    routing::{delete, get, post},
    Router,
};
use std::time::Duration;
use tower_http::{services::ServeDir, trace::TraceLayer};

pub(crate) async fn build_router(store: PgStore, config: &Config) -> anyhow::Result<Router> {
    let cleanup_store = store.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60 * 60));
        loop {
            interval.tick().await;
            let now = chrono::Utc::now();
            match cleanup_store.prune_auth_sessions(now).await {
                Ok(deleted) if deleted > 0 => {
                    tracing::info!(deleted, "removed expired or revoked auth sessions");
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(?error, "auth session cleanup failed");
                }
            }
        }
    });

    let events = tokio::sync::broadcast::channel(256).0;
    let dispatcher = christmas_greetings::postgres::outbox::PgOutboxDispatcher::new(store.pool());
    let feed_events = events.clone();
    tokio::spawn(async move {
        if let Err(error) = dispatcher.run(feed_events).await {
            tracing::error!(?error, "PostgreSQL outbox dispatcher stopped");
        }
    });
    let presence_events = shared::realtime::presence_events();
    let state = AppState {
        store,
        events,
        presence_events,
        presence: Arc::new(Mutex::new(HashMap::new())),
        config: config.clone(),
        admin_login_attempts: Arc::new(Mutex::new(HashMap::new())),
    };

    let avatar_dir = config.avatar_dir.clone();
    tokio::fs::create_dir_all(&avatar_dir).await?;
    let protected_routes = Router::new()
        .route("/api/auth/logout", post(features::auth::logout))
        .route("/api/me", get(features::auth::me))
        .route("/api/events", get(features::runtime::sse_events))
        .route("/api/presence", get(features::runtime::presence_ws))
        .route("/api/activity", get(features::greetings::list_activity))
        .route(
            "/api/greetings",
            get(features::greetings::list_greetings).post(features::greetings::submit),
        )
        .route(
            "/api/greetings/{public_id}/like",
            post(features::greetings::toggle_greeting_like),
        )
        .route("/api/leaderboard", get(features::leaderboard::leaderboard))
        .route("/api/campaign", get(features::campaigns::campaign_summary))
        .route(
            "/api/admin/campaign",
            post(features::campaigns::admin_create_campaign),
        )
        .route(
            "/api/admin/campaigns",
            get(features::campaigns::admin_list_campaigns)
                .post(features::campaigns::admin_create_named_campaign),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}",
            delete(features::campaigns::admin_delete_campaign),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}/phase/advance",
            post(features::campaigns::admin_advance_campaign_phase),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}/participants",
            get(features::participants::admin_campaign_participants),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}/invitations",
            post(features::invitations::admin_add_campaign_invitations),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}/links",
            get(features::invitations::admin_campaign_links),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}/invitations/{number}/reissue",
            post(features::invitations::admin_reissue_campaign_invitation),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}/invitations/{number}/revoke",
            post(features::invitations::admin_revoke_campaign_invitation),
        )
        .route(
            "/api/admin/participants",
            get(features::participants::admin_participants),
        )
        .route(
            "/api/admin/invitations/{number}/reissue",
            post(features::invitations::admin_reissue_invitation),
        )
        .route(
            "/api/admin/invitations/{number}/revoke",
            post(features::invitations::admin_revoke_invitation),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            features::auth::require_session,
        ));

    let admin_login_route = Router::new()
        .route("/api/auth/admin/login", post(features::auth::admin_login))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            features::auth::rate_limit_admin_login,
        ));

    let app = Router::new()
        .route("/api/health", get(features::runtime::health))
        .route(
            "/api/auth/participant/exchange",
            post(features::auth::participant_exchange),
        )
        .merge(protected_routes)
        .merge(admin_login_route)
        .nest_service("/avatars", ServeDir::new(&avatar_dir))
        .fallback_service(ServeDir::new("frontend").append_index_html_on_directories(true))
        .with_state(state)
        .layer(DefaultBodyLimit::max(7 * 1024 * 1024))
        .layer(TraceLayer::new_for_http());

    Ok(app)
}
