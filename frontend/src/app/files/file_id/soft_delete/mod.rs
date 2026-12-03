use topcoat::Result;
use topcoat::context::Cx;
use topcoat::router::{href, route};

use super::super::api;
use super::file_id;
use crate::auth::{Permission, require_permission};
use crate::forms::{done, refused};

#[route(POST)]
pub(crate) async fn soft_delete_file(cx: &Cx) -> Result<()> {
    require_permission(cx, Permission::FilesManage).await?;
    let id = *file_id(cx)?;
    match api::soft_delete(cx, id).await {
        Ok(()) => done(href!(super::super::files).resolve(cx)),
        Err(err) => Err(refused(cx, href!(super::file, file_id: id).resolve(cx), err)),
    }
}
