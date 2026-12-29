//! The server-rendered front-end, on Topcoat. It holds no token and no session
//! of its own: the back-end signs people in, and this application forwards the
//! browser's session cookie with every call. The modules are laid out in
//! `frontend/README.md`.

mod app;
mod auth;
mod backend;
mod components;
mod config;
mod content_security_policy;
mod flow_id;
mod forms;
mod i18n;
mod keycloak;
mod keycloak_cookies;
mod theme;
mod time_zone;

use topcoat::asset::{AssetBundle, RouterBuilderAssetExt};
use topcoat::cookie::CookieLayer;
use topcoat::runtime::RuntimeLayer;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::backend::Backend;
use crate::config::AppConfig;
use crate::content_security_policy::ContentSecurityPolicy;
use crate::flow_id::FlowIdLayer;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();

    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = AppConfig::load()?;
    tracing::info!(
        environment = ?config.environment,
        backend = %config.backend_url,
        "configuration loaded"
    );

    let router = app::router()
        .route(backend::proxy::api)
        .route(backend::proxy::uploads)
        .route(keycloak::authorize)
        .layer(CookieLayer::new())
        .assets(AssetBundle::load()?)
        .layer(RuntimeLayer::new())
        .layer(FlowIdLayer)
        .with(Backend::new(
            &config.backend_url,
            config.backend_timeout,
            config.session_cookie(),
        )?)
        .with(ContentSecurityPolicy::new(&config.storage_url)?)
        .with(config)
        .build();

    topcoat::start(router).await?;
    Ok(())
}
