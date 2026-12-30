//! Sign-in through Keycloak's hosted pages: `/authorize` starts the
//! authorization code flow with PKCE, `/callback` finishes it and opens the
//! session, `/session` answers who is signed in, `/logout` ends it.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;
use utoipa::IntoParams;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::SignInSettings;
use crate::identity::application::ports::IdentityPorts;
use crate::identity::application::service::IdentityService;
use crate::identity::infrastructure::http::csrf;
use crate::identity::infrastructure::http::error::ApiError;
use crate::identity::infrastructure::http::extract::{SESSION_KEY, sent_from_this_origin, signed_in, store};
use crate::identity::infrastructure::http::requests::UI_LOCALES;
use crate::identity::infrastructure::http::responses::SessionResponse;
use crate::identity::infrastructure::keycloak::pkce::{self, SignInTransaction};

const TRANSACTION_KEY: &str = "identity.sign_in";
/// The page of the client the sign-in returns to, kept in the session while Keycloak signs the person in.
const RETURN_KEY: &str = "identity.return_to";
const MOST_RETURN_LENGTH: usize = 2048;
const SCOPE: &str = "openid profile email";
const SIGN_IN_FAILED: &str = "sign_in_failed";
const STATE_MISMATCH: &str = "state_mismatch";
const ALLOWED_ACTIONS: [&str; 2] = ["CONFIGURE_TOTP", "UPDATE_PASSWORD"];
/// Keycloak's action removing one credential, named by its id: `delete_credential:<id>`.
const DELETE_CREDENTIAL: &str = "delete_credential:";
const UI_THEMES: [&str; 3] = ["system", "light", "dark"];

struct AuthState<P: IdentityPorts> {
    identity: Arc<IdentityService<P>>,
    settings: Arc<SignInSettings>,
}

impl<P: IdentityPorts> Clone for AuthState<P> {
    fn clone(&self) -> Self {
        Self {
            identity: self.identity.clone(),
            settings: self.settings.clone(),
        }
    }
}

pub fn auth_router<P: IdentityPorts>(identity: Arc<IdentityService<P>>, settings: SignInSettings) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(authorize))
        .routes(routes!(callback))
        .routes(routes!(current_session))
        .routes(routes!(logout))
        .with_state(AuthState {
            identity,
            settings: Arc::new(settings),
        })
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct AuthorizeQuery {
    kc_action: Option<String>,
    #[serde(default)]
    register: bool,
    /// The color theme the reader chose in the client, which Keycloak's pages open in.
    theme: Option<String>,
    /// The page of the client to return to once signed in, a path on the client's own site.
    return_to: Option<String>,
}

#[utoipa::path(
    get,
    path = "/authorize",
    tag = "Session",
    summary = "Send the browser to sign in at Keycloak",
    params(AuthorizeQuery),
    security(()),
    responses((status = 303, description = "The page of Keycloak to go to.")),
)]
async fn authorize<P: IdentityPorts>(
    State(state): State<AuthState<P>>,
    session: Session,
    headers: HeaderMap,
    Query(query): Query<AuthorizeQuery>,
) -> Result<Redirect, ApiError> {
    let transaction = SignInTransaction::new();
    session.insert(TRANSACTION_KEY, &transaction).await.map_err(store)?;
    match query.return_to.as_deref().and_then(page_on_this_site) {
        Some(page) => session.insert(RETURN_KEY, page).await.map_err(store)?,
        None => drop(session.remove::<String>(RETURN_KEY).await.map_err(store)?),
    }

    let keycloak = &state.settings.keycloak;
    let challenge = pkce::challenge_of(&transaction.code_verifier);
    let mut params: Vec<(&str, &str)> = vec![
        ("client_id", &keycloak.client_id),
        ("redirect_uri", &keycloak.callback_url),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("state", &transaction.state),
        ("code_challenge", &challenge),
        ("code_challenge_method", pkce::CHALLENGE_METHOD),
    ];
    let language = preferred_language(&headers);
    if let Some(language) = language {
        params.push(("ui_locales", language));
    }
    if let Some(action) = query.kc_action.as_deref().filter(|action| is_allowed_action(action)) {
        params.push(("kc_action", action));
    }
    if query.register {
        params.push(("prompt", "create"));
    }
    if let Some(theme) = supported_theme(query.theme.as_deref()) {
        params.push(("ui_theme", theme));
    }
    Ok(Redirect::to(&with_query(&keycloak.endpoint("auth"), &params)))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

#[utoipa::path(
    get,
    path = "/callback",
    tag = "Session",
    summary = "Finish the sign-in that Keycloak returns from",
    params(CallbackQuery),
    security(()),
    responses((status = 303, description = "The page of the application to go to.")),
)]
async fn callback<P: IdentityPorts>(
    State(state): State<AuthState<P>>,
    session: Session,
    cookies: Cookies,
    Query(query): Query<CallbackQuery>,
) -> Result<Redirect, ApiError> {
    let transaction = session
        .remove::<SignInTransaction>(TRANSACTION_KEY)
        .await
        .map_err(store)?;
    let post_login = &state.settings.post_login_url;
    let return_to = session.remove::<String>(RETURN_KEY).await.map_err(store)?;

    if let Some(error) = query.error {
        tracing::debug!("Keycloak returned an authorization error: {error}");
        return Ok(Redirect::to(&with_query(post_login, &[("error", SIGN_IN_FAILED)])));
    }
    let (Some(code), Some(returned_state), Some(transaction)) = (query.code, query.state, transaction) else {
        tracing::warn!("rejecting a sign-in callback whose state was not issued to this browser");
        return Ok(Redirect::to(&with_query(post_login, &[("error", STATE_MISMATCH)])));
    };
    if !pkce::same_state(&transaction.state, &returned_state) {
        tracing::warn!("rejecting a sign-in callback whose state was not issued to this browser");
        return Ok(Redirect::to(&with_query(post_login, &[("error", STATE_MISMATCH)])));
    }

    match state.identity.sign_in(&code, &transaction.code_verifier).await {
        Ok(signed_in) => {
            session.cycle_id().await.map_err(store)?;
            session.insert(SESSION_KEY, &signed_in).await.map_err(store)?;
            state.settings.csrf_cookie.rotate(&session, &cookies).await?;
            Ok(Redirect::to(&landing(post_login, return_to.as_deref())))
        }
        Err(err) => {
            tracing::warn!("sign-in could not be completed: {err}");
            Ok(Redirect::to(&with_query(post_login, &[("error", SIGN_IN_FAILED)])))
        }
    }
}

#[utoipa::path(
    get,
    path = "/session",
    tag = "Session",
    summary = "Get the signed-in person",
    security(()),
    responses((status = 200, description = "The signed-in person.", body = SessionResponse), (status = 204, description = "Nobody is signed in.")),
)]
async fn current_session(session: Session) -> Result<Response, ApiError> {
    Ok(match signed_in(&session).await? {
        Some(signed_in) => Json(SessionResponse::from(&signed_in)).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

#[utoipa::path(
    post,
    path = "/logout",
    tag = "Session",
    summary = "Sign out",
    security(()),
    responses((status = 204, description = "The session is over.")),
)]
async fn logout<P: IdentityPorts>(
    State(state): State<AuthState<P>>,
    method: Method,
    headers: HeaderMap,
    session: Session,
    cookies: Cookies,
) -> Result<StatusCode, ApiError> {
    if !sent_from_this_origin(&method, &headers) {
        return Err(ApiError::CrossSiteRequest);
    }
    if let Some(current) = signed_in(&session).await? {
        csrf::verify(&method, &headers, &session).await?;
        state.identity.sign_out(&current).await;
    }
    session.flush().await.map_err(store)?;
    state.settings.csrf_cookie.clear(&cookies);
    Ok(StatusCode::NO_CONTENT)
}

/// An action Keycloak may run for a signed-in person: setting up the second factor,
/// changing the password, or removing a credential named by its UUID, which Keycloak
/// removes only when it is the person's own.
fn is_allowed_action(action: &str) -> bool {
    ALLOWED_ACTIONS.contains(&action)
        || action
            .strip_prefix(DELETE_CREDENTIAL)
            .is_some_and(|id| uuid::Uuid::try_parse(id).is_ok())
}

/// A path on the client's own site, so the sign-in cannot send the browser elsewhere: one
/// that starts with a single `/`, with no backslash and no control character.
fn page_on_this_site(path: &str) -> Option<&str> {
    let on_this_site = path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
        && path.len() <= MOST_RETURN_LENGTH;
    on_this_site.then_some(path)
}

/// Where a completed sign-in lands: the page it was started from, on the client's
/// address, or the client's start page.
fn landing(post_login: &str, page: Option<&str>) -> String {
    page.and_then(|page| url::Url::parse(post_login).ok()?.join(page).ok())
        .map_or_else(|| post_login.to_owned(), String::from)
}

fn preferred_language(headers: &HeaderMap) -> Option<&'static str> {
    let accepted = headers.get(header::ACCEPT_LANGUAGE)?.to_str().ok()?;
    accepted
        .split(',')
        .filter_map(|part| part.split(';').next())
        .map(|tag| tag.trim().split('-').next().unwrap_or_default().to_ascii_lowercase())
        .find_map(|language| UI_LOCALES.into_iter().find(|supported| *supported == language))
}

fn supported_theme(theme: Option<&str>) -> Option<&'static str> {
    UI_THEMES.into_iter().find(|supported| Some(*supported) == theme)
}

fn with_query(base: &str, params: &[(&str, &str)]) -> String {
    let query = params
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let separator = if base.contains('?') { '&' } else { '?' };
    format!("{base}{separator}{query}")
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue, header};

    use super::{is_allowed_action, landing, page_on_this_site, preferred_language, supported_theme, with_query};

    #[test]
    fn a_sign_in_returns_only_to_a_page_of_the_clients_own_site() {
        assert_eq!(page_on_this_site("/files/7?tab=history"), Some("/files/7?tab=history"));
        for elsewhere in [
            "https://evil.test/",
            "//evil.test/",
            "/\\evil.test",
            "files",
            "/a\nb",
            "",
        ] {
            assert_eq!(page_on_this_site(elsewhere), None, "{elsewhere:?}");
        }
        assert_eq!(page_on_this_site(&format!("/{}", "a".repeat(2048))), None);
    }

    #[test]
    fn a_completed_sign_in_lands_on_the_page_it_started_from() {
        assert_eq!(
            landing("http://localhost:3000/", Some("/files/7?tab=history")),
            "http://localhost:3000/files/7?tab=history"
        );
        assert_eq!(landing("http://localhost:3000/", None), "http://localhost:3000/");
    }

    #[test]
    fn passes_on_only_the_actions_of_the_account_page() {
        assert!(is_allowed_action("CONFIGURE_TOTP"));
        assert!(is_allowed_action("UPDATE_PASSWORD"));
        assert!(is_allowed_action(
            "delete_credential:90062308-97cf-410a-afe5-06680a07a349"
        ));
        assert!(!is_allowed_action("delete_credential"));
        assert!(!is_allowed_action("delete_credential:otp&prompt=none"));
        assert!(!is_allowed_action("delete_account"));
    }

    #[test]
    fn picks_the_first_supported_language() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT_LANGUAGE,
            HeaderValue::from_static("de-DE,pl;q=0.9,en;q=0.8"),
        );
        assert_eq!(preferred_language(&headers), Some("pl"));
        assert_eq!(preferred_language(&HeaderMap::new()), None);
    }

    #[test]
    fn passes_on_only_a_theme_keycloak_knows() {
        assert_eq!(supported_theme(Some("dark")), Some("dark"));
        assert_eq!(supported_theme(Some("sepia")), None);
        assert_eq!(supported_theme(None), None);
    }

    #[test]
    fn encodes_query_values() {
        assert_eq!(
            with_query(
                "http://k/auth",
                &[("scope", "openid profile"), ("redirect_uri", "http://a/b?c=d")]
            ),
            "http://k/auth?scope=openid%20profile&redirect_uri=http%3A%2F%2Fa%2Fb%3Fc%3Dd"
        );
    }
}
