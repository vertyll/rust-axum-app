use reqwest::Method;
use topcoat::context::Cx;

use crate::auth::api::User;
use crate::backend::{self, BackendError, Page, PageRequest, segment};

pub async fn users(cx: &Cx, request: PageRequest) -> Result<Page<User>, BackendError> {
    backend::json(cx, backend::request(cx, Method::GET, "/users").query(&request)).await
}

pub async fn user(cx: &Cx, id: &str) -> Result<User, BackendError> {
    backend::json(
        cx,
        backend::request(cx, Method::GET, &format!("/users/{}", segment(id))),
    )
    .await
}

pub async fn assign_role(cx: &Cx, user_id: &str, role: &str) -> Result<(), BackendError> {
    let path = format!("/admin/users/{}/roles/{}", segment(user_id), segment(role));
    backend::send(cx, backend::request(cx, Method::PUT, &path)).await?;
    Ok(())
}

pub async fn remove_role(cx: &Cx, user_id: &str, role: &str) -> Result<(), BackendError> {
    let path = format!("/admin/users/{}/roles/{}", segment(user_id), segment(role));
    backend::send(cx, backend::request(cx, Method::DELETE, &path)).await?;
    Ok(())
}
