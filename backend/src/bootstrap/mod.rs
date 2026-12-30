//! Composition root — the only place naming concrete adapters. Dependency
//! injection is constructor calls plus the aliases below, all resolved at
//! compile time; nothing imports this module.

pub mod config;
mod description;

use std::sync::Arc;
use std::time::Duration as StdDuration;

use axum::Extension;
use axum::Json;
use axum::Router;
use axum::http::Request;
use axum::middleware::{from_fn, from_fn_with_state};
use fred::prelude::{ClientLike, Config as RedisConfig, PerformanceConfig, Pool as RedisPool, ReconnectPolicy};
use jiff::{SignedDuration, Timestamp};
use secrecy::ExposeSecret;
use tokio_util::sync::CancellationToken;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::trace::TraceLayer;
use tower_sessions::cookie::SameSite;
use tower_sessions::cookie::time::Duration;
use tower_sessions::{Expiry, SessionManagerLayer};
use tracing::Instrument;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::files::application::permissions::CATALOGUE as FILES_CATALOGUE;
use crate::files::application::{FileStorage, FilesService};
use crate::files::domain::FileRepository;
use crate::files::infrastructure::http as files_http;
use crate::files::infrastructure::persistence::ToastyFileRepository;
use crate::files::infrastructure::storage::{LocalFileStorage, S3FileStorage, S3Settings, Storages};
use crate::identity::application::IdentityService;
use crate::identity::application::permissions::CATALOGUE as IDENTITY_CATALOGUE;
use crate::identity::application::ports::IdentityPorts;
use crate::identity::domain::{Catalogue, IdentityError};
use crate::identity::infrastructure::http as identity_http;
use crate::identity::infrastructure::keycloak::{
    HttpRealmAdmin, HttpTokenEndpoint, JwksTokenVerifier, KeycloakSettings, SharedRefreshes,
};
use crate::identity::infrastructure::persistence::{
    ToastyPermissionRegistry, ToastyRoleRepository, ToastyUserRepository,
};
use crate::identity::infrastructure::session_store::RedisSessionStore;
use crate::keycloak_account::application::{AccountApi, KeycloakAccountService};
use crate::keycloak_account::infrastructure::http as keycloak_account_http;
use crate::keycloak_account::infrastructure::keycloak::HttpAccountApi;
use crate::shared_http::pagination::Paging;
use crate::shared_http::public_url::PublicUrl;
use crate::shared_http::{flow_id, problem, timeout};
use crate::shared_kernel::messages::Messages;
use crate::translations::application::TranslationsService;
use crate::translations::application::permissions::CATALOGUE as TRANSLATIONS_CATALOGUE;
use crate::translations::domain::TranslationRepository;
use crate::translations::infrastructure::defaults;
use crate::translations::infrastructure::http as translations_http;
use crate::translations::infrastructure::persistence::ToastyTranslationRepository;
use config::AppConfig;

/// A pure type-level bundle: it only names which adapter satisfies each
/// port. Adding a port means one associated type here — nothing else.
#[derive(Clone)]
pub struct ProductionPorts;

impl IdentityPorts for ProductionPorts {
    type Users = ToastyUserRepository;
    type Roles = ToastyRoleRepository;
    type Permissions = ToastyPermissionRegistry;
    type Tokens = HttpTokenEndpoint;
    type Realm = HttpRealmAdmin;
    type Verifier = JwksTokenVerifier;
}

/// What every module checks and the roles they ship with, registered with
/// the identity module at start-up.
pub const CATALOGUES: [Catalogue; 3] = [IDENTITY_CATALOGUE, FILES_CATALOGUE, TRANSLATIONS_CATALOGUE];

/// The texts of one area of the front-end's pages, which live here so that an
/// administrator may edit them too.
macro_rules! front_end {
    ($area:literal) => {
        Messages {
            owner: concat!("front-end ", $area),
            pl: include_str!(concat!("../../i18n/", $area, "/pl.json")),
            en: include_str!(concat!("../../i18n/", $area, "/en.json")),
        }
    };
}

pub const MESSAGES: [Messages; 12] = [
    crate::shared_http::MESSAGES,
    crate::identity::MESSAGES,
    crate::keycloak_account::MESSAGES,
    crate::files::MESSAGES,
    crate::translations::MESSAGES,
    front_end!("layout"),
    front_end!("common"),
    front_end!("home"),
    front_end!("account"),
    front_end!("files"),
    front_end!("admin"),
    front_end!("legal"),
];

pub type AppIdentityService = IdentityService<ProductionPorts>;

pub type AppKeycloakAccountService = KeycloakAccountService<HttpAccountApi>;

pub type AppFilesService = FilesService<ToastyFileRepository, Storages>;

pub type AppTranslationsService = TranslationsService<ToastyTranslationRepository>;

/// The services of every module, on the production adapters unless a test names others.
pub struct Services<
    P: IdentityPorts = ProductionPorts,
    A: AccountApi = HttpAccountApi,
    R = ToastyFileRepository,
    S = Storages,
    T = ToastyTranslationRepository,
> {
    pub identity: Arc<IdentityService<P>>,
    pub keycloak_account: Arc<KeycloakAccountService<A>>,
    pub files: Arc<FilesService<R, S>>,
    /// The local disk, which also serves its signed links under `/uploads`.
    pub local_files: LocalFileStorage,
    pub translations: Arc<TranslationsService<T>>,
}

pub fn build_services(db: &toasty::Db, config: &AppConfig, redis: RedisPool) -> anyhow::Result<Services> {
    let keycloak = keycloak_settings(config);

    let identity: AppIdentityService = IdentityService::new(
        ToastyUserRepository::new(db.clone()),
        ToastyRoleRepository::new(db.clone()),
        ToastyPermissionRegistry::new(db.clone()),
        HttpTokenEndpoint::new(
            keycloak.clone(),
            SharedRefreshes::new(redis, &config.sessions.redis_key_prefix),
        )?,
        HttpRealmAdmin::new(keycloak.clone())?,
        JwksTokenVerifier::new(&keycloak)?,
    );

    let keycloak_account = KeycloakAccountService::new(HttpAccountApi::new(&keycloak.realm_url)?);

    let local_files = LocalFileStorage::new(
        &config.files.upload_dir,
        &config.files.base_url,
        config.files.signing_key.clone(),
    );
    let s3 = &config.files.s3;
    let object_store = S3FileStorage::new(&S3Settings {
        endpoint: s3.endpoint.clone(),
        public_endpoint: s3.public_endpoint.clone(),
        region: s3.region.clone(),
        bucket: s3.bucket.clone(),
        access_key: s3.access_key.clone(),
        secret_key: s3.secret_key.clone(),
    });
    let files = FilesService::new(
        ToastyFileRepository::new(db.clone()),
        Storages::new(config.files.storage, local_files.clone(), object_store),
        config.files.max_size,
    );

    let translations = TranslationsService::new(
        ToastyTranslationRepository::new(db.clone()),
        defaults::shipped(&MESSAGES)?,
    );

    Ok(Services {
        identity: Arc::new(identity),
        keycloak_account: Arc::new(keycloak_account),
        files: Arc::new(files),
        local_files,
        translations: Arc::new(translations),
    })
}

/// How long one Redis command may take, including the wait for a connection
/// that is being re-established, before it fails.
const REDIS_COMMAND_TIMEOUT: StdDuration = StdDuration::from_secs(2);

/// The first and the longest wait between two attempts to reconnect to Redis,
/// in milliseconds; each wait doubles the one before.
const REDIS_RECONNECT_DELAY_MS: (u32, u32) = (100, 30_000);

/// How long an API request may take before it is answered `503`: longer than
/// two calls to Keycloak one after another, shorter than the front-end's wait.
const REQUEST_TIMEOUT: StdDuration = StdDuration::from_secs(25);

/// Connects to Redis, which holds the browser sessions and coordinates token
/// refreshes, so the application holds no state of its own between requests.
/// A lost connection is re-established for as long as it takes, and no
/// command waits for it longer than `REDIS_COMMAND_TIMEOUT`.
pub async fn redis(config: &AppConfig) -> anyhow::Result<RedisPool> {
    let performance = PerformanceConfig {
        default_command_timeout: REDIS_COMMAND_TIMEOUT,
        ..PerformanceConfig::default()
    };
    let (min_delay, max_delay) = REDIS_RECONNECT_DELAY_MS;
    let reconnect = ReconnectPolicy::new_exponential(0, min_delay, max_delay, 2);
    let pool = RedisPool::new(
        RedisConfig::from_url(config.sessions.redis_url.expose_secret())?,
        Some(performance),
        None,
        Some(reconnect),
        1,
    )?;
    pool.init().await?;
    Ok(pool)
}

/// Assembles the HTTP router: the routes of the modules, behind what every request passes through.
pub fn router(services: &Services, config: &AppConfig, redis: RedisPool) -> Router {
    let csrf_cookie = identity_http::CsrfCookie::new(config.sessions.cookie_secure);

    let sign_in = identity_http::SignInSettings {
        keycloak: keycloak_settings(config),
        post_login_url: config.keycloak.post_login_url.clone(),
        csrf_cookie,
    };

    let public_url = PublicUrl::new(&config.paging.public_url);
    let paging = Paging::new(config.paging.cursor_key, public_url.clone());
    let sessions = SessionManagerLayer::new(RedisSessionStore::new(redis, &config.sessions.redis_key_prefix))
        .with_name(config.sessions.cookie_name())
        .with_http_only(true)
        .with_same_site(SameSite::Lax)
        .with_secure(config.sessions.cookie_secure)
        .with_path("/")
        .with_expiry(Expiry::OnInactivity(Duration::seconds(
            config.sessions.inactivity_timeout_seconds,
        )));

    Router::from(routes(services, sign_in, paging, public_url))
        .fallback(problem::not_found)
        .layer(sessions)
        .layer(CatchPanicLayer::custom(problem::panicked))
        .layer(
            // The span names the path only: a query may carry an authorization code or a link's signature.
            // At the level the application logs at by default, or the lines would lack the flow id.
            TraceLayer::new_for_http().make_span_with(|request: &Request<_>| {
                tracing::info_span!(
                    "request",
                    flow_id = flow_id::of(request),
                    method = %request.method(),
                    path = %request.uri().path(),
                )
            }),
        )
        .layer(from_fn(flow_id::follow))
}

/// The routes of every module and their description. The composition root decides which of them sit behind the auth
/// guard; the modules only provide them.
fn routes<P, A, R, S, T>(
    services: &Services<P, A, R, S, T>,
    sign_in: identity_http::SignInSettings,
    paging: Paging,
    public_url: PublicUrl,
) -> OpenApiRouter
where
    P: IdentityPorts,
    A: AccountApi,
    R: FileRepository,
    S: FileStorage,
    T: TranslationRepository,
{
    let auth_layer = from_fn_with_state(
        identity_http::Authentication::new(services.identity.clone(), sign_in.csrf_cookie),
        identity_http::authenticate::<P>,
    );

    // The account on Keycloak shares `/users/me` with the account mirrored here.
    let users_routes = identity_http::users_router(services.identity.clone())
        .merge(keycloak_account_http::account_router(services.keycloak_account.clone()))
        .layer(auth_layer.clone());

    let files_routes = files_http::files_router(services.files.clone()).layer(auth_layer.clone());

    let uploads_routes = files_http::uploads_router(services.local_files.clone());

    let translations_admin_routes =
        translations_http::translations_admin_router(services.translations.clone()).layer(auth_layer.clone());

    let roles_routes = identity_http::roles_router(services.identity.clone()).layer(auth_layer);

    // Every route but the local disk's, whose transfers last as long as the file takes.
    let api_routes = OpenApiRouter::new()
        .nest("/auth", identity_http::auth_router(services.identity.clone(), sign_in))
        .nest("/users", users_routes)
        .nest("/files", files_routes)
        .nest(
            "/translations",
            translations_http::translations_public_router(services.translations.clone()),
        )
        .nest("/admin/translations", translations_admin_routes)
        .nest("/admin", roles_routes)
        .routes(routes!(health))
        .layer(Extension(paging))
        .layer(Extension(public_url))
        .layer(from_fn_with_state(REQUEST_TIMEOUT, timeout::within));

    description::describe(api_routes.nest("/uploads", uploads_routes))
}

/// How long an allowed upload may stay pending before it counts as abandoned.
const ABANDONED_AFTER: SignedDuration = SignedDuration::from_hours(6);

/// How often abandoned uploads are looked for.
const SWEEP_EVERY: std::time::Duration = std::time::Duration::from_mins(15);

/// Removes abandoned uploads every `SWEEP_EVERY` until `shutdown` is cancelled.
pub async fn sweep_abandoned_uploads(files: Arc<AppFilesService>, shutdown: CancellationToken) {
    let mut ticks = tokio::time::interval(SWEEP_EVERY);
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            _ = ticks.tick() => {}
        }
        // No request began this, so each sweep is followed by an id of its own.
        let sweep = tracing::info_span!("sweep", flow_id = %Uuid::new_v4());
        remove_abandoned_uploads(&files).instrument(sweep).await;
    }
}

async fn remove_abandoned_uploads(files: &AppFilesService) {
    let before = Timestamp::now() - ABANDONED_AFTER;
    match files.sweep_abandoned(before).await {
        Ok(0) => {}
        Ok(removed) => tracing::info!(removed, "abandoned uploads removed"),
        Err(err) => tracing::warn!("abandoned uploads could not be removed: {err}"),
    }
}

pub async fn register_permissions(services: &Services) -> Result<(), IdentityError> {
    services.identity.register(&CATALOGUES).await
}

fn keycloak_settings(config: &AppConfig) -> KeycloakSettings {
    KeycloakSettings {
        realm_url: config.keycloak.realm_url.clone(),
        client_id: config.keycloak.client_id.clone(),
        client_secret: config.keycloak.client_secret.clone(),
        audience: config.keycloak.audience.clone(),
        callback_url: config.keycloak.callback_url.clone(),
    }
}

#[utoipa::path(
    get,
    path = "/health",
    tag = "Health",
    summary = "Get whether the application runs",
    security(()),
    responses((status = 200, description = "It runs.", body = HashMap<String, String>)),
)]
async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "UP" }))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    use jiff::Timestamp;
    use secrecy::SecretString;

    use super::{CATALOGUES, MESSAGES, Services, routes};
    use crate::files::application::testing::files_harness;
    use crate::files::infrastructure::storage::LocalFileStorage;
    use crate::identity::application::testing::Harness as IdentityHarness;
    use crate::identity::infrastructure::http::{CsrfCookie, SignInSettings};
    use crate::identity::infrastructure::keycloak::KeycloakSettings;
    use crate::keycloak_account::application::KeycloakAccountService;
    use crate::keycloak_account::application::testing::FakeAccountApi;
    use crate::shared_http::pagination::{CursorKey, Paging};
    use crate::shared_http::public_url::PublicUrl;
    use crate::translations::application::TranslationsService;
    use crate::translations::application::testing::InMemoryTranslations;
    use crate::translations::domain::{Language, Translation, TranslationStatus, icu};
    use crate::translations::infrastructure::defaults::shipped;

    /// Describes the API from its routes, and leaves the description where the linter of CI reads it.
    #[tokio::test]
    async fn every_route_is_described() {
        let services = Services {
            identity: Arc::new(IdentityHarness::new().await.service),
            keycloak_account: Arc::new(KeycloakAccountService::new(FakeAccountApi::default())),
            files: Arc::new(files_harness().0),
            local_files: LocalFileStorage::new("uploads", "http://localhost", SecretString::from("key")),
            translations: Arc::new(TranslationsService::new(
                InMemoryTranslations::default(),
                BTreeMap::new(),
            )),
        };
        let sign_in = SignInSettings {
            keycloak: KeycloakSettings {
                realm_url: String::new(),
                client_id: String::new(),
                client_secret: SecretString::from(""),
                audience: String::new(),
                callback_url: String::new(),
            },
            post_login_url: String::new(),
            csrf_cookie: CsrfCookie::new(true),
        };
        let public_url = PublicUrl::new("");
        let paging = Paging::new(CursorKey::new([0; 32]), public_url.clone());

        let description = routes(&services, sign_in, paging, public_url).into_openapi();

        for path in [
            "/auth/session",
            "/users/me",
            "/users/me/language",
            "/files/{id}",
            "/admin/roles",
            "/uploads/{key}",
        ] {
            assert!(description.paths.paths.contains_key(path), "{path} is not described");
        }
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/openapi");
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("openapi.json"), description.to_pretty_json().unwrap()).unwrap();
    }

    #[test]
    fn a_message_shipped_in_both_languages_uses_the_same_placeholders_in_each() {
        let catalogue = shipped(&MESSAGES).unwrap();

        let differing: Vec<&String> = catalogue
            .iter()
            .filter(|(_, text)| Language::ALL.into_iter().all(|language| text.has(language)))
            .filter(|(_, text)| icu::placeholders(&text.pl) != icu::placeholders(&text.en))
            .map(|(key, _)| key)
            .collect();

        assert_eq!(differing, Vec::<&String>::new());
    }

    #[test]
    fn a_message_nobody_may_change_is_shipped_in_both_languages() {
        let incomplete: Vec<String> = shipped(&MESSAGES)
            .unwrap()
            .into_iter()
            .map(|(key, text)| Translation::new(key, text, Timestamp::UNIX_EPOCH))
            .filter(|translation| translation.is_locked() && translation.is_in(TranslationStatus::Missing))
            .map(|translation| translation.key)
            .collect();

        assert_eq!(incomplete, Vec::<String>::new());
    }

    #[test]
    fn every_permission_has_one_module_and_every_stock_grant_is_declared() {
        let mut names = BTreeSet::new();
        for permission in CATALOGUES.iter().flat_map(|catalogue| catalogue.permissions) {
            assert!(names.insert(permission.name), "{} is declared twice", permission.name);
        }
        for grant in CATALOGUES
            .iter()
            .flat_map(|catalogue| catalogue.stock_roles)
            .flat_map(|role| role.grants)
        {
            assert!(names.contains(grant), "{grant} is granted but not declared");
        }
    }
}
