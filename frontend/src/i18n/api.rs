use std::collections::BTreeMap;

use reqwest::Method;
use serde::Deserialize;
use topcoat::context::Cx;

use super::Lang;
use crate::backend::{self, BackendError};

#[derive(Deserialize)]
struct Catalogue {
    entries: BTreeMap<String, String>,
}

pub async fn catalog(cx: &Cx, lang: Lang) -> Result<BTreeMap<String, String>, BackendError> {
    let path = format!("/api/translations/{}", lang.code());
    let catalogue: Catalogue = backend::json(cx, backend::public_request(cx, Method::GET, &path)).await?;
    Ok(catalogue.entries)
}
