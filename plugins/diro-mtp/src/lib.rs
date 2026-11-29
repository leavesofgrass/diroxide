//! The phone plugin (alpha 6; spike S3): phones and cameras over MTP, as
//! places such as `mtp://device/storage/path`, through mtp-rs.
//!
//! The rules this crate will keep, as lane MT builds it:
//!
//! - **No device is touched unasked.** A phone is opened only for a place
//!   the user asked for, and every call to it goes under a time limit:
//!   the Windows driver can stall any call for minutes.
//! - **Nothing claimed that did not happen.** A delete that timed out may
//!   still finish on the phone, so the words never say it failed.
//! - **Words first.** Every line carries its meaning in the first 40
//!   cells; the host adds the plugin's name last.
//!
//! The orchestrator's skeleton (the plan's commit 3) answers the
//! handshake and nothing else: no place, no command. mtp-rs is declared
//! and not called yet.

pub mod plugin;
pub mod rpc;
