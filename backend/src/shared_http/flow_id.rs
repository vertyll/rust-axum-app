//! The id a request is followed by: every line logged for the request has it,
//! and the response returns it, so whoever reports a fault can say which
//! request it was.

use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use uuid::Uuid;

pub const HEADER: HeaderName = HeaderName::from_static("x-flow-id");

const MAX_LENGTH: usize = 128;

/// Middleware, for `from_fn`, outside every layer that logs or refuses: takes
/// the caller's id or makes one, and leaves it in the request's headers for
/// the layers inside.
pub async fn follow(mut request: Request, next: Next) -> Response {
    let flow_id = request
        .headers()
        .get(HEADER)
        .filter(|received| is_well_formed(received))
        .cloned()
        .unwrap_or_else(made_here);
    request.headers_mut().insert(HEADER, flow_id.clone());
    let mut response = next.run(request).await;
    response.headers_mut().insert(HEADER, flow_id);
    response
}

/// The id [`follow`] left in the request.
pub fn of<B>(request: &axum::http::Request<B>) -> &str {
    request
        .headers()
        .get(HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

/// Anything else a caller sends could forge a part of the log.
fn is_well_formed(received: &HeaderValue) -> bool {
    let bytes = received.as_bytes();
    (1..=MAX_LENGTH).contains(&bytes.len())
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/+_=-".contains(byte))
}

fn made_here() -> HeaderValue {
    HeaderValue::from_str(&Uuid::new_v4().to_string()).expect("a UUID is made of characters a header may have")
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::http::Request;
    use axum::middleware::from_fn;
    use axum::routing::get;
    use tower::ServiceExt;

    use super::{HEADER, follow, of};

    /// The id the handler saw and the one the response returned.
    async fn ids(received: Option<&str>) -> (String, String) {
        let app = Router::new()
            .route(
                "/",
                get(|request: Request<Body>| async move { of(&request).to_owned() }),
            )
            .layer(from_fn(follow));
        let mut request = Request::get("/");
        if let Some(received) = received {
            request = request.header(HEADER, received);
        }
        let response = app.oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
        let returned = response.headers()[HEADER].to_str().unwrap().to_owned();
        let seen = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (String::from_utf8(seen.to_vec()).unwrap(), returned)
    }

    #[tokio::test]
    async fn a_request_keeps_the_id_it_came_with() {
        let (seen, returned) = ids(Some("GKY7oDhpSiKY_gAAAABZ_A")).await;

        assert_eq!(seen, "GKY7oDhpSiKY_gAAAABZ_A");
        assert_eq!(returned, seen);
    }

    #[tokio::test]
    async fn a_request_without_an_id_is_given_one() {
        let (seen, returned) = ids(None).await;

        assert_ne!(seen, "");
        assert_eq!(returned, seen);
    }

    #[tokio::test]
    async fn an_id_that_cannot_be_taken_is_replaced() {
        for received in ["", "a b", "a{b}", &"x".repeat(129)] {
            let (seen, _) = ids(Some(received)).await;

            assert_ne!(seen, "");
            assert_ne!(seen, received);
        }
    }
}
