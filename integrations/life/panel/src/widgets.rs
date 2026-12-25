//! Kontrolki używane przez strony tej integracji.
use crate::panel::Panel;
pub use ngine_ui::widgets::*;
pub type Cx<'a> = gpui::Context<'a, Panel>;
