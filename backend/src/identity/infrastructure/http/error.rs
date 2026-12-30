//! Error presentation: the single place mapping `IdentityError` to statuses
//! and problem documents.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use crate::identity::domain::IdentityError;
use crate::shared_http::problem::{Problem, StatusProblem, problem_kinds};

problem_kinds! {
    /// The refusals of the identity module.
    pub enum IdentityProblem {
        CsrfTokenInvalid => (FORBIDDEN, "auth.errors.csrf_token_invalid"),
        CrossSiteRequest => (FORBIDDEN, "auth.errors.cross_site_request"),
        InvalidToken => (UNAUTHORIZED, "auth.errors.invalid_token"),
        SignInRejected => (UNAUTHORIZED, "auth.errors.sign_in_rejected"),
        SessionExpired => (UNAUTHORIZED, "auth.errors.session_expired"),
        UserNotFound => (NOT_FOUND, "auth.errors.user_not_found"),
        RoleNotFound => (NOT_FOUND, "roles.errors.not_found"),
        RoleAlreadyExists => (CONFLICT, "roles.errors.already_exists"),
        LastUnrestrictedRole => (CONFLICT, "roles.errors.last_unrestricted_role"),
        SystemRole => (CONFLICT, "roles.errors.system_role"),
        UnrestrictedRole => (CONFLICT, "roles.errors.unrestricted_role"),
        RoleStillAssigned => (CONFLICT, "roles.errors.still_assigned"),
        LastUnrestrictedHolder => (CONFLICT, "roles.errors.last_unrestricted_holder"),
        IdentityProviderUnavailable => (SERVICE_UNAVAILABLE, "auth.errors.identity_provider_unavailable"),
    }
}

#[derive(Debug)]
pub enum ApiError {
    Identity(IdentityError),
    Validation(validator::ValidationErrors),
    /// An unsafe request the session authenticates came without the session's
    /// CSRF token in `X-XSRF-TOKEN`.
    CsrfTokenRejected,
    /// A sign-out came from another site, as its `Sec-Fetch-Site` says.
    CrossSiteRequest,
}

impl From<IdentityError> for ApiError {
    fn from(err: IdentityError) -> Self {
        Self::Identity(err)
    }
}

impl From<validator::ValidationErrors> for ApiError {
    fn from(errors: validator::ValidationErrors) -> Self {
        Self::Validation(errors)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            ApiError::Identity(err) => identity_problem(err),
            ApiError::Validation(errors) => Problem::validation(&errors),
            ApiError::CsrfTokenRejected => Problem::new(IdentityProblem::CsrfTokenInvalid),
            ApiError::CrossSiteRequest => Problem::new(IdentityProblem::CrossSiteRequest),
        }
        .into_response()
    }
}

fn identity_problem(err: IdentityError) -> Problem {
    use IdentityError as E;
    match err {
        E::InvalidEmail => Problem::field("email", "users.validators.email.invalid_format"),
        E::Unauthenticated => Problem::of_status(StatusCode::UNAUTHORIZED, StatusProblem::AuthenticationRequired),
        E::InvalidToken => Problem::new(IdentityProblem::InvalidToken),
        E::SignInRejected => Problem::new(IdentityProblem::SignInRejected),
        E::SessionExpired => Problem::new(IdentityProblem::SessionExpired),
        E::PermissionDenied(permission) => Problem::of_status(StatusCode::FORBIDDEN, StatusProblem::PermissionDenied)
            .with_arg("permission", permission),
        E::UserNotFound => Problem::new(IdentityProblem::UserNotFound),
        E::InvalidRoleName => Problem::field("name", "roles.validators.name.invalid_format"),
        E::RoleNotFound => Problem::new(IdentityProblem::RoleNotFound),
        E::RoleAlreadyExists => Problem::new(IdentityProblem::RoleAlreadyExists),
        E::UnknownPermission(name) => Problem::field("permissions", "roles.validators.permissions.unknown")
            .with_field_arg("permissions", "permission", name),
        E::LastUnrestrictedRole => Problem::new(IdentityProblem::LastUnrestrictedRole),
        E::SystemRole => Problem::new(IdentityProblem::SystemRole),
        E::UnrestrictedRole => Problem::new(IdentityProblem::UnrestrictedRole),
        E::RoleStillAssigned => Problem::new(IdentityProblem::RoleStillAssigned),
        E::LastUnrestrictedHolder => Problem::new(IdentityProblem::LastUnrestrictedHolder),
        E::IdentityProviderUnavailable(detail) => {
            tracing::error!("identity provider unavailable: {detail}");
            Problem::new(IdentityProblem::IdentityProviderUnavailable)
        }
        E::SessionStoreFailure(detail) => {
            tracing::error!("session store failure: {detail}");
            Problem::internal()
        }
        E::PersistenceFailure(detail) => {
            tracing::error!("persistence failure: {detail}");
            Problem::internal()
        }
        E::CorruptData(detail) => {
            tracing::error!("corrupt data: {detail}");
            Problem::internal()
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;

    use super::ApiError;
    use crate::identity::domain::IdentityError;

    #[test]
    fn maps_errors_to_statuses() {
        let cases = [
            (IdentityError::Unauthenticated, StatusCode::UNAUTHORIZED),
            (IdentityError::SessionExpired, StatusCode::UNAUTHORIZED),
            (IdentityError::PermissionDenied("USERS_VIEW"), StatusCode::FORBIDDEN),
            (IdentityError::RoleAlreadyExists, StatusCode::CONFLICT),
            (IdentityError::LastUnrestrictedRole, StatusCode::CONFLICT),
            (IdentityError::InvalidRoleName, StatusCode::BAD_REQUEST),
            (IdentityError::UserNotFound, StatusCode::NOT_FOUND),
            (
                IdentityError::IdentityProviderUnavailable("down".into()),
                StatusCode::SERVICE_UNAVAILABLE,
            ),
            (
                IdentityError::PersistenceFailure("down".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
        ];
        for (err, status) in cases {
            assert_eq!(ApiError::from(err).into_response().status(), status);
        }
        assert_eq!(
            ApiError::CsrfTokenRejected.into_response().status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            ApiError::CrossSiteRequest.into_response().status(),
            StatusCode::FORBIDDEN
        );
    }
}
