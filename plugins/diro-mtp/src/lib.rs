//! The phone plugin (alpha 6): phones and cameras over MTP, as places such
//! as `mtp://pixel-7/internal-shared-storage/DCIM`, through mtp-rs.
//!
//! This step holds the parts the provider is built from: the place's
//! text, the words, the names of a folder, the seam to the phones and the
//! limits on a call's stillness. The provider comes in the next step.

pub mod calls;
pub mod fuzzing;
pub mod lines;
pub mod names;
pub mod phone;
pub mod place;
pub mod plugin;
pub mod rpc;
