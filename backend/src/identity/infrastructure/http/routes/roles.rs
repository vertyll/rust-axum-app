//! Roles and what they grant, and who holds which role. The composition
//! root nests these under `/admin`, behind the auth layer.

use std::sync::Arc;

use axum::extract::{OriginalUri, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::{Extension, Json};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use validator::Validate;

use super::Identity;
use crate::identity::application::permissions::{RolesManage, RolesView, UsersManage};
use crate::identity::application::ports::IdentityPorts;
use crate::identity::application::service::IdentityService;
use crate::identity::domain::UserId;
use crate::identity::infrastructure::http::error::ApiError;
use crate::identity::infrastructure::http::extract::Permitted;
use crate::identity::infrastructure::http::requests::{NewRoleRequest, RoleChangesRequest};
use crate::identity::infrastructure::http::responses::{ModuleResponse, RoleResponse};
use crate::shared_http::pagination::{ListResponse, PageQuery, PageResponse, PagedList};
use crate::shared_http::problem::{JsonBody, PathParam};
use crate::shared_http::public_url::PublicUrl;

pub fn roles_router<P: IdentityPorts>(identity: Arc<IdentityService<P>>) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(permissions))
        .routes(routes!(list_roles, create_role))
        .routes(routes!(get_role, update_role, delete_role))
        .routes(routes!(assign_role, remove_role))
        .with_state(identity)
}

#[utoipa::path(
    get,
    path = "/permissions",
    tag = "Roles",
    summary = "Get every permission by module",
    security(("bearerAuth" = ["ROLES_VIEW"])),
    responses((status = 200, description = "The permissions.", body = ListResponse<ModuleResponse>)),
)]
async fn permissions<P: IdentityPorts>(
    State(identity): Identity<P>,
    Permitted(_caller, _): Permitted<RolesView>,
) -> Result<Json<ListResponse<ModuleResponse>>, ApiError> {
    let items = ModuleResponse::grouped(identity.permissions().await?);
    Ok(Json(ListResponse { items }))
}

#[utoipa::path(
    get,
    path = "/roles",
    tag = "Roles",
    summary = "Get the roles by pages",
    params(
        PageQuery,
        ("Prefer" = Option<String>, Header, description = "With return=total-count the page says how many entries the list has."),
    ),
    security(("bearerAuth" = ["ROLES_VIEW"])),
    responses((status = 200, description = "A page of the roles.", body = PageResponse<RoleResponse>)),
)]
async fn list_roles<P: IdentityPorts>(
    State(identity): Identity<P>,
    Permitted(_caller, _): Permitted<RolesView>,
    list: PagedList<String>,
) -> Result<PageResponse<RoleResponse>, ApiError> {
    let roles = identity.list_roles().await?;
    Ok(list.answer(list.page().slice(roles, |role| role.name.to_string(), Ord::cmp)))
}

#[utoipa::path(
    get,
    path = "/roles/{name}",
    tag = "Roles",
    summary = "Get a role",
    params(("name" = String, Path)),
    security(("bearerAuth" = ["ROLES_VIEW"])),
    responses((status = 200, description = "The role.", body = RoleResponse)),
)]
async fn get_role<P: IdentityPorts>(
    State(identity): Identity<P>,
    Permitted(_caller, _): Permitted<RolesView>,
    PathParam(name): PathParam<String>,
) -> Result<Json<RoleResponse>, ApiError> {
    Ok(Json(identity.get_role(&name).await?.into()))
}

#[utoipa::path(
    post,
    path = "/roles",
    tag = "Roles",
    summary = "Create a role",
    request_body = NewRoleRequest,
    security(("bearerAuth" = ["ROLES_MANAGE"])),
    responses((status = 201, description = "The role.", body = RoleResponse, headers(("Location" = String, description = "The address of the role.")))),
)]
async fn create_role<P: IdentityPorts>(
    State(identity): Identity<P>,
    Permitted(_caller, _): Permitted<RolesManage>,
    Extension(public_url): Extension<PublicUrl>,
    OriginalUri(roles): OriginalUri,
    JsonBody(request): JsonBody<NewRoleRequest>,
) -> Result<impl IntoResponse, ApiError> {
    request.validate()?;
    let role = identity.create_role(request.into()).await?;
    let address = public_url.of(&format!("{}/{}", roles.path(), role.name));
    let location = [(header::LOCATION, address)];
    Ok((StatusCode::CREATED, location, Json(RoleResponse::from(role))))
}

#[utoipa::path(
    put,
    path = "/roles/{name}",
    tag = "Roles",
    summary = "Change a role",
    params(("name" = String, Path)),
    request_body = RoleChangesRequest,
    security(("bearerAuth" = ["ROLES_MANAGE"])),
    responses((status = 200, description = "The role.", body = RoleResponse)),
)]
async fn update_role<P: IdentityPorts>(
    State(identity): Identity<P>,
    Permitted(_caller, _): Permitted<RolesManage>,
    PathParam(name): PathParam<String>,
    JsonBody(request): JsonBody<RoleChangesRequest>,
) -> Result<Json<RoleResponse>, ApiError> {
    request.validate()?;
    Ok(Json(identity.update_role(&name, request.into()).await?.into()))
}

#[utoipa::path(
    delete,
    path = "/roles/{name}",
    tag = "Roles",
    summary = "Delete a role",
    params(("name" = String, Path)),
    security(("bearerAuth" = ["ROLES_MANAGE"])),
    responses((status = 204, description = "The role is gone.")),
)]
async fn delete_role<P: IdentityPorts>(
    State(identity): Identity<P>,
    Permitted(_caller, _): Permitted<RolesManage>,
    PathParam(name): PathParam<String>,
) -> Result<StatusCode, ApiError> {
    identity.delete_role(&name).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/users/{id}/roles/{name}",
    tag = "Roles",
    summary = "Give a user a role",
    params(("id" = i64, Path), ("name" = String, Path)),
    security(("bearerAuth" = ["USERS_MANAGE"])),
    responses((status = 204, description = "The user has the role.")),
)]
async fn assign_role<P: IdentityPorts>(
    State(identity): Identity<P>,
    Permitted(_caller, _): Permitted<UsersManage>,
    PathParam((id, name)): PathParam<(i64, String)>,
) -> Result<StatusCode, ApiError> {
    identity.assign_role(UserId(id), &name).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    path = "/users/{id}/roles/{name}",
    tag = "Roles",
    summary = "Take a role from a user",
    params(("id" = i64, Path), ("name" = String, Path)),
    security(("bearerAuth" = ["USERS_MANAGE"])),
    responses((status = 204, description = "The user does not have the role.")),
)]
async fn remove_role<P: IdentityPorts>(
    State(identity): Identity<P>,
    Permitted(_caller, _): Permitted<UsersManage>,
    PathParam((id, name)): PathParam<(i64, String)>,
) -> Result<StatusCode, ApiError> {
    identity.remove_role(UserId(id), &name).await?;
    Ok(StatusCode::NO_CONTENT)
}
