use topcoat::Result;
use topcoat::context::Cx;
use topcoat::router::{href, route};

use super::super::api;
use super::role_name;
use crate::auth::{Permission, require_permission};
use crate::forms::{done, refused};

#[route(POST)]
pub(crate) async fn delete_role(cx: &Cx) -> Result<()> {
    require_permission(cx, Permission::RolesManage).await?;
    let name = role_name(cx).to_owned();
    match api::delete_role(cx, &name).await {
        Ok(()) => done(href!(super::super::roles).resolve(cx)),
        Err(err) => Err(refused(cx, href!(super::role, role_name: name).resolve(cx), err)),
    }
}
