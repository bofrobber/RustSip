pub mod core;
pub mod transport;
pub mod message;
pub mod transaction;
pub mod dialog;
pub mod runtime;
pub mod auth;
pub mod ua;
pub mod error;

pub use error::SipError;

fn main() {
    println!("RustSIP Library - SIP Protocol Implementation");
}
