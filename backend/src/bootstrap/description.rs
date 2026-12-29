//! What the description of the API says of the API itself, and what all its operations share. A test writes the
//! description, which CI lints; the application does not serve it.

use utoipa::OpenApi;
use utoipa::openapi::extensions::Extensions;
use utoipa::openapi::path::{Operation, PathItem};
use utoipa::openapi::response::{Response, ResponseBuilder};
use utoipa::openapi::schema::{Components, Schema};
use utoipa::openapi::security::{Http, HttpAuthScheme, SecurityScheme};
use utoipa::openapi::{Content, Ref, RefOr};
use utoipa_axum::router::OpenApiRouter;

use crate::shared_http::problem::Problem;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Rust Axum App API",
        description = "The files, the users and their roles, and the translations of the application",
        contact(name = "Vertyll", url = "https://github.com/vertyll/rust-axum-app"),
    ),
    servers((url = "/", description = "The deployment decides where the API is served.")),
    tags(
        (name = "Files", description = "The files and what is known of them"),
        (name = "Health", description = "Whether the application runs"),
        (name = "Roles", description = "The roles, what they grant and who holds them"),
        (name = "Session", description = "Signing in and out, and the session of the browser"),
        (name = "Translation administration", description = "Changing the texts of the interface"),
        (name = "Translations", description = "The texts of the interface"),
        (name = "Uploads", description = "The bytes of the files kept on the local disk"),
        (name = "Users", description = "The people who may use the application"),
    ),
    components(schemas(Problem)),
)]
struct Api;

/// Never changed, and never copied to another API.
const API_ID: &str = "09b58e67-de4b-4302-89f4-c55fe0c801a8";

/// Describes what the operations of `router` share: the token they ask for, and how they refuse.
pub(super) fn describe(router: OpenApiRouter) -> OpenApiRouter {
    let (router, mut api) = router.split_for_parts();
    api.merge(Api::openapi());
    api.info = Api::openapi().info;
    // The derive writes an empty one for a crate that names no license.
    api.info.license = None;
    api.info.extensions = Some(
        Extensions::builder()
            .add("x-api-id", API_ID)
            .add("x-audience", "component-internal")
            .build(),
    );
    let components = api.components.get_or_insert_default();
    components.add_security_scheme("bearerAuth", SecurityScheme::Http(bearer_token()));
    refer_to_the_items(components);
    let refusal = refusal();
    for operation in api.paths.paths.values_mut().flat_map(operations) {
        operation
            .responses
            .responses
            .insert("default".to_owned(), refusal.clone().into());
    }
    OpenApiRouter::with_openapi(api).merge(router.into())
}

/// Names the type of the items in a list, which the derive writes out in full: `PageResponse_FileResponse` holds
/// items of `FileResponse`.
fn refer_to_the_items(components: &mut Components) {
    for (name, schema) in &mut components.schemas {
        let Some((_, item)) = name.split_once('_') else {
            continue;
        };
        if let RefOr::T(Schema::Object(list)) = schema
            && let Some(RefOr::T(Schema::Array(items))) = list.properties.get_mut("items")
        {
            items.items = Ref::from_schema_name(item).into();
        }
    }
}

fn bearer_token() -> Http {
    let mut scheme = Http::new(HttpAuthScheme::Bearer);
    scheme.bearer_format = Some("JWT".to_owned());
    scheme.description =
        Some("An access token of Keycloak; the browser is signed in by its session cookie instead".to_owned());
    scheme
}

fn refusal() -> Response {
    ResponseBuilder::new()
        .description("The request was refused.")
        .content(
            "application/problem+json",
            Content::new(Some(Ref::from_schema_name("Problem"))),
        )
        .build()
}

fn operations(item: &mut PathItem) -> impl Iterator<Item = &mut Operation> {
    [
        &mut item.get,
        &mut item.put,
        &mut item.post,
        &mut item.patch,
        &mut item.delete,
    ]
    .into_iter()
    .flatten()
}
