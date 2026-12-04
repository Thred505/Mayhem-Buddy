//! Augur's windows, drawn with egui. Nothing here opens a window or touches Windows; the app hands
//! these functions an egui `Ui`, and `augur-preview` renders them to PNG on Linux.

pub mod brand;
pub mod fonts;
pub mod theme;
