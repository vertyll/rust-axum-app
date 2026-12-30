use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::Identity;
use crate::identity::application::permissions::UsersView;
use crate::identity::application::ports::IdentityPorts;
use crate::identity::application::service::IdentityService;
use crate::identity::domain::UserId;
use crate::identity::infrastructure::http::error::ApiError;
use crate::identity::infrastructure::http::extract::{Auth, Permitted};
use crate::identity::infrastructure::http::responses::{GrantsResponse, UserResponse};
use crate::shared_http::pagination::{PageQuery, PageResponse, PagedList};
use crate::shared_http::problem::PathParam;

pub fn users_router<P: IdentityPorts>(identity: Arc<IdentityService<P>>) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list_users))
        .routes(routes!(me))
        .routes(routes!(my_permissions))
        .routes(routes!(get_user))
        .with_state(identity)
}

#[utoipa::path(
    get,
    path = "/me",
    tag = "Users",
    summary = "Get the account of the caller",
    security(("bearerAuth" = [])),
    responses((status = 200, description = "The account.", body = UserResponse)),
)]
async fn me<P: IdentityPorts>(
    State(identity): Identity<P>,
    Auth(caller): Auth,
) -> Result<Json<UserResponse>, ApiError> {
    Ok(Json(identity.get_user(caller.user_id).await?.into()))
}

#[utoipa::path(
    get,
    path = "/me/permissions",
    tag = "Users",
    summary = "Get what the caller may do",
    security(("bearerAuth" = [])),
    responses((status = 200, description = "The permissions.", body = GrantsResponse)),
)]
async fn my_permissions(Auth(caller): Auth) -> Json<GrantsResponse> {
    Json(GrantsResponse::from(&caller.grants))
}

#[utoipa::path(
    get,
    path = "/",
    tag = "Users",
    summary = "Get the users by pages",
    params(
        PageQuery,
        ("Prefer" = Option<String>, Header, description = "With return=total-count the page says how many entries the list has."),
    ),
    security(("bearerAuth" = ["USERS_VIEW"])),
    responses((status = 200, description = "A page of the users.", body = PageResponse<UserResponse>)),
)]
async fn list_users<P: IdentityPorts>(
    State(identity): Identity<P>,
    Permitted(_caller, _): Permitted<UsersView>,
    list: PagedList<i64>,
) -> Result<PageResponse<UserResponse>, ApiError> {
    Ok(list.answer(identity.list_users(list.page()).await?))
}

#[utoipa::path(
    get,
    path = "/{id}",
    tag = "Users",
    summary = "Get a user",
    params(("id" = i64, Path)),
    security(("bearerAuth" = ["USERS_VIEW"])),
    responses((status = 200, description = "The user.", body = UserResponse)),
)]
async fn get_user<P: IdentityPorts>(
    State(identity): Identity<P>,
    Permitted(_caller, _): Permitted<UsersView>,
    PathParam(id): PathParam<i64>,
) -> Result<Json<UserResponse>, ApiError> {
    Ok(Json(identity.get_user(UserId(id)).await?.into()))
}
