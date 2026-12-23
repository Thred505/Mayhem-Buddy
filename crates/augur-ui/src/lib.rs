//! Augur's windows, drawn with egui: the startup window, the main status window, the Options window
//! and the overlay on the game. Nothing here opens a window or touches Windows; the app hands these
//! functions an egui `Ui` or `Painter`, and `augur-preview` renders them to PNG on Linux.

pub mod brand;
pub mod combo;
pub mod fonts;
pub mod lobby;
pub mod note_fit;
pub mod options;
pub mod overlay;
pub mod place;
pub mod place_live;
pub mod shell;
pub mod startup;
pub mod status;
pub mod theme;
