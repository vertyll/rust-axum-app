//! What every module's HTTP adapter shares: problem documents, paging, the time
//! limit on a request and the id it is followed by.

pub(crate) mod description;
pub mod flow_id;
pub mod pagination;

pub const MESSAGES: crate::shared_kernel::messages::Messages = crate::shared_kernel::messages::Messages {
    owner: "shared_http",
    pl: include_str!("i18n/pl.json"),
    en: include_str!("i18n/en.json"),
};
pub mod problem;
pub mod public_url;
pub mod timeout;
