//! Augur's windows, drawn with egui: the startup window and the main status window. Nothing here
//! opens a window or touches Windows; the app hands these functions an egui `Ui`, and
//! `augur-preview` renders them to PNG on Linux.

pub mod brand;
pub mod fonts;
pub mod place;
pub mod shell;
pub mod startup;
pub mod status;
pub mod theme;
