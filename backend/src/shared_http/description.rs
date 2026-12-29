//! What the modules' routes need to describe themselves.

use utoipa::ToSchema;

/// The bytes of a file, which JSON has no type for.
#[derive(ToSchema)]
#[schema(value_type = String, format = Binary)]
#[expect(dead_code, reason = "only the description names it")]
pub(crate) struct Bytes(Vec<u8>);
