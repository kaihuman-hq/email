//! Contract shared by the agent work packages (plan 2.1; frozen: change only through the plan).

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Scope {
    MailSearch,
    MailRead,
    ContactsRead,
    CalendarRead,
    DraftsWrite,
    SendRequest,
    OrganizeWrite,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Scope::MailSearch => "mail.search",
            Scope::MailRead => "mail.read",
            Scope::ContactsRead => "contacts.read",
            Scope::CalendarRead => "calendar.read",
            Scope::DraftsWrite => "drafts.write",
            Scope::SendRequest => "send.request",
            Scope::OrganizeWrite => "organize.write",
        }
    }

    pub fn parse(s: &str) -> Option<Scope> {
        Some(match s {
            "mail.search" => Scope::MailSearch,
            "mail.read" => Scope::MailRead,
            "contacts.read" => Scope::ContactsRead,
            "calendar.read" => Scope::CalendarRead,
            "drafts.write" => Scope::DraftsWrite,
            "send.request" => Scope::SendRequest,
            "organize.write" => Scope::OrganizeWrite,
            _ => return None,
        })
    }
}

/// Request extension, inserted only by `agent::auth::bearer`.
#[derive(Clone, Debug)]
pub struct Grant {
    /// 16 hex chars, also the draft key part.
    pub id: String,
    pub client_name: String,
    pub scopes: Vec<Scope>,
    pub expires_at: i64,
    pub personal: bool,
    pub ip: Option<std::net::IpAddr>,
}

pub struct AuditRow<'a> {
    pub grant: &'a str,
    pub ip: Option<std::net::IpAddr>,
    pub event: &'a str,
    pub args: &'a str,
    pub result: &'a str,
    pub items: i64,
    pub bytes: i64,
}
