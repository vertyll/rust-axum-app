//! Where clients reach the API, which every whole address in an answer begins
//! with. It is configured rather than taken from the request, whose `Host`
//! anyone may choose.

use std::sync::Arc;

/// The router carries it as an extension.
#[derive(Debug, Clone)]
pub struct PublicUrl(Arc<str>);

impl PublicUrl {
    #[must_use]
    pub fn new(url: &str) -> Self {
        Self(url.trim_end_matches('/').into())
    }

    /// The whole address of `path`, which starts with `/`.
    #[must_use]
    pub fn of(&self, path: &str) -> String {
        format!("{}{path}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::PublicUrl;

    #[test]
    fn an_address_begins_with_where_clients_reach_the_api() {
        for url in ["https://app.example/api", "https://app.example/api/"] {
            assert_eq!(
                PublicUrl::new(url).of("/admin/roles/editor"),
                "https://app.example/api/admin/roles/editor"
            );
        }
    }
}
