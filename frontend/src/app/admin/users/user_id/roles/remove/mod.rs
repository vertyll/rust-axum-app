use topcoat::Result;
use topcoat::context::Cx;
use topcoat::router::content::Form;
use topcoat::router::{href, route};

use super::super::super::api;
use super::super::user_id;
use super::RoleChoice;
use crate::auth::{Permission, require_permission};
use crate::forms::{done, refused};

#[route(POST)]
pub(crate) async fn remove_role(cx: &Cx, Form(choice): Form<RoleChoice>) -> Result<()> {
    require_permission(cx, Permission::UsersManage).await?;
    let id = *user_id(cx)?;
    let page = href!(super::super::user, user_id: id).resolve(cx);
    match api::remove_role(cx, id, &choice.role).await {
        Ok(()) => done(page),
        Err(err) => Err(refused(cx, page, err)),
    }
}
