use std::collections::BTreeMap;

use reqwest::Method;
use serde::Deserialize;
use topcoat::context::Cx;

use super::Lang;
use crate::backend::{self, BackendError};

#[derive(Deserialize)]
struct Catalog {
    entries: BTreeMap<String, String>,
}

pub async fn catalog(cx: &Cx, lang: Lang) -> Result<BTreeMap<String, String>, BackendError> {
    let path = format!("/translations/{}", lang.code());
    let catalog: Catalog = backend::json(cx, backend::public_request(cx, Method::GET, &path)).await?;
    Ok(catalog.entries)
}
