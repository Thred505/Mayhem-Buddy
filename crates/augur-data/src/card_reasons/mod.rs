//! Card reasons: one short line per champion for each card that stands out (S and A: why it's
//! strong; D: why it's weak), the pairs measured strong for that champion, and the cards that feed
//! each other. All worked out here; Augur only looks them up (`augur_core::reasons`).

pub mod facts;
pub mod hand;
pub mod kit;
pub mod links;
pub mod rules;
pub mod tables;
pub mod text;
