//! The reader's time zone. The server cannot know it, so `time_zone.js`
//! records the one the browser reports in a cookie, and every later page
//! shows its dates there.

use jiff::tz::TimeZone;
use topcoat::context::Cx;
use topcoat::cookie::{Cookies, cookies};

pub const TIME_ZONE_COOKIE: &str = "time_zone";

/// The IANA name `time_zone.js` last recorded, when it has: not yet on the
/// first page a browser loads, nor where scripts are off.
pub fn recorded(cx: &Cx) -> Option<String> {
    cookies(cx)
        .get(TIME_ZONE_COOKIE)
        .map(|cookie| cookie.value().to_owned())
}

/// The zone of `name`, or UTC when none was recorded or the database does not
/// know the name; the dates then name UTC, so the reader is never misled.
#[must_use]
pub fn resolve(name: Option<&str>) -> TimeZone {
    let Some(name) = name else {
        return TimeZone::UTC;
    };
    TimeZone::get(name).unwrap_or_else(|err| {
        tracing::debug!(
            name,
            "the recorded time zone is unknown, so dates are shown in UTC: {err}"
        );
        TimeZone::UTC
    })
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::resolve;

    #[test]
    fn resolves_a_recorded_zone_by_its_name() {
        assert_eq!(resolve(Some("Europe/Warsaw")).iana_name(), Some("Europe/Warsaw"));
    }

    #[test]
    fn shows_utc_until_a_zone_is_recorded_or_when_it_is_unknown() {
        assert_eq!(resolve(None), TimeZone::UTC);
        assert_eq!(resolve(Some("Mars/Olympus_Mons")), TimeZone::UTC);
    }
}
