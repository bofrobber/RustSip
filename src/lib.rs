// RustSIP - A SIP protocol library in Rust
//! A comprehensive SIP (Session Initiation Protocol) library implementation in Rust.
//! 
//! This library provides a complete implementation of the SIP protocol as defined in RFC 3261,
//! including message parsing, transport layer, transaction management, dialog management,
//! authentication, and high-level User Agent APIs.

pub mod core;
pub mod error;
pub mod message;
pub mod transport;
pub mod transaction;
pub mod dialog;
pub mod runtime;
pub mod auth;
pub mod ua;

// Re-export commonly used types
pub use core::{Method, Uri, HeaderMap, HeaderValue, Version, TransactionId, DialogId};
pub use error::SipError;
pub use message::SipMessage;
pub use transport::{Transport, TransportType, UdpTransport, TcpTransport};
pub use transaction::{TransactionApi, ClientTransaction, ServerTransaction};
pub use dialog::{Dialog, DialogManager};
pub use runtime::SipRuntime;
pub use auth::{DigestAuthenticator, Credentials};
pub use ua::{UserAgent, UserAgentConfig};