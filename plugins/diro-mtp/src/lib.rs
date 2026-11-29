//! The phone plugin (alpha 6): phones and cameras over MTP, as places such
//! as `mtp://pixel-7/internal-shared-storage/DCIM`, through mtp-rs.
//!
//! The rules this crate keeps:
//!
//! - **No device is touched unasked.** Only `real` lists or opens real
//!   hardware, and only the program's `main` builds it. A phone is opened
//!   for a place the host asks for, and every call to it goes under a
//!   limit on its stillness ([`calls`]): the Windows driver can stall a
//!   call for minutes.
//! - **Nothing claimed that did not happen.** A delete that ran into the
//!   limit may still finish on the phone, so the words never say it
//!   failed; after a limit nothing more is sent for that work.
//! - **Nothing decided for the owner.** A phone has no trash; a delete or
//!   a replace there is for good, and goes through the engine's own
//!   question for a place with no trash.
//! - **No serial number leaves `real`,** and none of the crate's own error
//!   text reaches the owner or the host.
//! - **Words first.** Every line carries its meaning in the first 40
//!   cells ([`lines`]); the host adds the plugin's name last.

pub mod calls;
pub mod device;
pub mod fuzzing;
pub mod lines;
pub mod names;
pub mod phone;
pub mod place;
pub mod plugin;
pub mod provider;
pub mod real;
pub mod rpc;
pub mod spool;
