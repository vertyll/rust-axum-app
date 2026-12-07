pub mod http;
pub mod keycloak;
pub mod persistence;
pub mod session_store;

/// The Redis tag the adapters' tests run, kept equal to `docker-compose.local.yml`.
#[cfg(test)]
pub(crate) const REDIS_TEST_TAG: &str = "8.12.1-alpine";
