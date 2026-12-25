//! The admin panel: the session, the editor forms and the lists.

pub mod banners;
pub mod books;
pub mod create;
pub mod edit;
pub mod form;
pub mod gallery;
pub mod grid;
pub mod kinds;
pub mod lang;
pub mod list;
pub mod orders;
pub mod pages;
pub mod session;
pub mod template;
pub mod theme;
pub mod urls;
pub mod widget;

pub use edit::{Edit, NEW};
pub use form::{Form, Val};
pub use session::Admin;
