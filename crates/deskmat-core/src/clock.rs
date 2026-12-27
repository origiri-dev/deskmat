//! The time of day and the date, as the programs show them.

use time::format_description::BorrowedFormatItem;
use time::macros::format_description;
use time::{Date, OffsetDateTime};

/// A minute of a day, where the user is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment(OffsetDateTime);

impl Moment {
    pub fn now() -> Self {
        let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
        Self(now.truncate_to_minute())
    }

    fn format(self, format: &[BorrowedFormatItem<'_>]) -> String {
        // Every part of these formats is known.
        self.0.format(format).unwrap_or_default()
    }

    /// `09:05`
    pub fn time(self) -> String {
        self.format(format_description!("[hour]:[minute]"))
    }

    /// `Mon, Dec 28`
    pub fn date(self) -> String {
        self.format(format_description!(
            "[weekday repr:short], [month repr:short] [day padding:none]"
        ))
    }

    /// The time in two lines, for where there is hardly room for more.
    pub fn narrow_time(self) -> String {
        self.format(format_description!("[hour]\n[minute]"))
    }

    /// The date in two lines.
    pub fn narrow_date(self) -> String {
        self.format(format_description!(
            "[weekday repr:short]\n[day padding:none]"
        ))
    }

    pub fn day(self) -> Date {
        self.0.date()
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn a_moment_reads_wide_and_narrow() {
        let moment = Moment(datetime!(2026-01-04 09:05 +9));
        assert_eq!(moment.time(), "09:05");
        assert_eq!(moment.date(), "Sun, Jan 4");
        assert_eq!(moment.narrow_time(), "09\n05");
        assert_eq!(moment.narrow_date(), "Sun\n4");
    }
}
