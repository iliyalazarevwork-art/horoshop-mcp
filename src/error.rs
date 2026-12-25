//! One error type for the whole server.
//!
//! A model reads these. Each error says what happened, whether the same call can
//! help when it is repeated, and what to do instead.

use serde_json::{Value, json};
use std::fmt;

pub type Result<T = Value> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The arguments are wrong. The same call fails again.
    BadArgs,
    /// The record, the page or the operation does not exist.
    NotFound,
    /// The store did not accept the login, the password or the token.
    Auth,
    /// The API module of this store is off. Only Horoshop support turns it on.
    ApiModuleOff,
    /// The hourly limit of the store is used up.
    RateLimited,
    /// The store understood the request and refused it.
    Rejected,
    /// The connection failed or the answer did not come in time.
    Network,
    /// The admin panel answered with a page that this server does not understand.
    UnexpectedPage,
    /// A person did not give this server the right to do it.
    Denied,
    /// The change is risky. A person must confirm it.
    NeedsConfirm,
    /// The store said «saved», the second read shows another value.
    NotSaved,
    /// The configuration of this server is wrong.
    Config,
    /// A defect in this server.
    Internal,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Kind::BadArgs => "bad_args",
            Kind::NotFound => "not_found",
            Kind::Auth => "auth",
            Kind::ApiModuleOff => "api_module_off",
            Kind::RateLimited => "rate_limited",
            Kind::Rejected => "rejected",
            Kind::Network => "network",
            Kind::UnexpectedPage => "unexpected_page",
            Kind::Denied => "denied",
            Kind::NeedsConfirm => "needs_confirm",
            Kind::NotSaved => "not_saved",
            Kind::Config => "config",
            Kind::Internal => "internal",
        }
    }

    /// True when the same call can succeed later without a change.
    pub fn retry(self) -> bool {
        matches!(self, Kind::Network | Kind::RateLimited)
    }
}

#[derive(Debug, Clone)]
pub struct Error {
    pub kind: Kind,
    pub message: String,
    pub hint: Option<String>,
    /// In a box: an error travels through every function, so it must be small.
    pub details: Option<Box<Value>>,
}

impl Error {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into(), hint: None, details: None }
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn details(mut self, details: Value) -> Self {
        self.details = Some(Box::new(details));
        self
    }

    pub fn to_json(&self) -> Value {
        let mut e = json!({ "code": self.kind.code(), "message": self.message, "retry": self.kind.retry() });
        if let Some(h) = &self.hint {
            e["hint"] = json!(h);
        }
        if let Some(d) = &self.details {
            e["details"] = (**d).clone();
        }
        json!({ "error": e })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.code(), self.message)?;
        if let Some(h) = &self.hint {
            write!(f, " ({h})")?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {}

/// Short constructors, one for each kind that the operations use often.
pub fn bad_args(m: impl Into<String>) -> Error {
    Error::new(Kind::BadArgs, m)
}
pub fn not_found(m: impl Into<String>) -> Error {
    Error::new(Kind::NotFound, m)
}
pub fn rejected(m: impl Into<String>) -> Error {
    Error::new(Kind::Rejected, m)
}
pub fn unexpected(m: impl Into<String>) -> Error {
    Error::new(Kind::UnexpectedPage, m)
}
pub fn needs_confirm(m: impl Into<String>) -> Error {
    Error::new(Kind::NeedsConfirm, m)
}
pub fn internal(m: impl Into<String>) -> Error {
    Error::new(Kind::Internal, m)
}
