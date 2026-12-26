//! Screener destination by notice kind (zero plan F5).

use crate::db::Container;

/// Suggested container for a Screener thread: Records for `receipt` / `order` / `shipping` /
/// `security` / `account`, Done for `code` / `review`, Feed for bulk / list mail, none
/// otherwise (people).
pub fn suggest_dest(notice_kind: Option<&str>, bulk: bool) -> Option<Container> {
    match notice_kind {
        Some("receipt" | "order" | "shipping" | "security" | "account") => {
            Some(Container::PaperTrail)
        }
        Some("code" | "review") => Some(Container::Done),
        _ if bulk => Some(Container::Feed),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_map_to_containers() {
        for k in ["receipt", "order", "shipping", "security", "account"] {
            assert_eq!(
                suggest_dest(Some(k), false),
                Some(Container::PaperTrail),
                "{k}"
            );
            assert_eq!(
                suggest_dest(Some(k), true),
                Some(Container::PaperTrail),
                "{k}"
            );
        }
        assert_eq!(suggest_dest(Some("code"), false), Some(Container::Done));
        assert_eq!(suggest_dest(Some("code"), true), Some(Container::Done));
        assert_eq!(suggest_dest(Some("review"), false), Some(Container::Done));
        assert_eq!(suggest_dest(None, true), Some(Container::Feed));
        assert_eq!(suggest_dest(Some("ci"), true), Some(Container::Feed));
        assert_eq!(suggest_dest(Some("ci"), false), None);
        assert_eq!(suggest_dest(None, false), None);
        assert_eq!(suggest_dest(Some("unknown"), false), None);
    }
}
