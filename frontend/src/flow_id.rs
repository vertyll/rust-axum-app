//! The id a request is followed by, from here through every call it makes to
//! the back-end: each line logged for the request has it, and the response
//! returns it, so whoever reports a fault can say which request it was.

use topcoat::context::{Cx, context};
use topcoat::router::header::{HeaderName, HeaderValue};
use topcoat::router::request::{headers, method, uri};
use topcoat::router::response::response_headers;
use topcoat::router::{Body, Layer, LayerFuture, Next, Path};
use tracing::Instrument;
use uuid::Uuid;

pub const HEADER: HeaderName = HeaderName::from_static("x-flow-id");

const MAX_LENGTH: usize = 128;

#[derive(Debug, Clone)]
struct FlowId(HeaderValue);

/// The id of the request, for the calls made on its behalf.
pub fn flow_id(cx: &Cx) -> &HeaderValue {
    &context::<FlowId>(cx).0
}

/// Takes the caller's id or makes one, for everything inside. Without a path,
/// it is outside every layer that has one.
pub struct FlowIdLayer;

impl Layer for FlowIdLayer {
    fn path(&self) -> Option<&Path> {
        None
    }

    fn handle<'a>(&'a self, cx: &'a Cx, body: Body, next: Next<'a>) -> LayerFuture<'a> {
        let flow_id = headers(cx)
            .get(HEADER)
            .filter(|received| is_well_formed(received))
            .cloned()
            .unwrap_or_else(made_here);
        let span = tracing::info_span!(
            "request",
            flow_id = flow_id.to_str().unwrap_or_default(),
            method = %method(cx),
            path = uri(cx).path(),
        );
        let request = async move {
            let cx = cx.with(FlowId(flow_id.clone()));
            let result = next.run(&cx, body).await;
            match result {
                Ok(mut response) => {
                    response.headers_mut().insert(HEADER, flow_id);
                    Ok(response)
                }
                // The router builds the error's response after the layers.
                Err(error) => {
                    response_headers(&cx).append(HEADER, flow_id);
                    Err(error)
                }
            }
        };
        Box::pin(request.instrument(span))
    }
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
    use topcoat::Result;
    use topcoat::context::Cx;
    use topcoat::router::response::Response;
    use topcoat::router::{Body, Router, StatusCode, route};

    use super::{FlowIdLayer, HEADER, flow_id};

    /// Answers with the id it runs under, in a header of its own.
    #[route(GET "/seen")]
    async fn seen(cx: &Cx) -> Result<Response> {
        Ok(Response::builder()
            .header("seen", flow_id(cx))
            .body(Body::empty())
            .expect("an id is a header value"))
    }

    async fn answer(path: &str, received: Option<&str>) -> Response {
        let router = Router::builder().route(seen).layer(FlowIdLayer).build();
        let mut request = topcoat::router::request::Request::builder().uri(path);
        if let Some(received) = received {
            request = request.header(HEADER, received);
        }
        router.handle(request.body(Body::empty()).unwrap()).await
    }

    #[tokio::test]
    async fn a_request_keeps_the_id_it_came_with() {
        let response = answer("/seen", Some("GKY7oDhpSiKY_gAAAABZ_A")).await;

        assert_eq!(response.headers()["seen"], "GKY7oDhpSiKY_gAAAABZ_A");
        assert_eq!(response.headers()[HEADER], "GKY7oDhpSiKY_gAAAABZ_A");
    }

    #[tokio::test]
    async fn an_id_that_is_missing_or_cannot_be_taken_is_made_here() {
        for received in [None, Some(""), Some("a b"), Some("a{b}"), Some(&*"x".repeat(129))] {
            let response = answer("/seen", received).await;
            let returned = response.headers()[HEADER].to_str().unwrap();

            assert_ne!(returned, "");
            assert_ne!(Some(returned), received);
            assert_eq!(response.headers()["seen"], returned);
        }
    }

    #[tokio::test]
    async fn an_error_returns_the_id_too() {
        let response = answer("/missing", Some("abc")).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response.headers()[HEADER], "abc");
    }
}
