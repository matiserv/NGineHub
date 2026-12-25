//! Zakładki okna.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div};
use steelngine_core::catalog;

use crate::widgets::{panel_box, warning};

pub mod equalizer;
pub mod games;
pub mod headset;
pub mod keyboard;
pub mod lighting;
pub mod macros;
pub mod mic;
pub mod mix;
pub mod mouse;
pub mod program;
pub mod screens;

/// Uczciwa uwaga przy modelu, którego nie mieliśmy w ręku.
fn untested(model: Option<u16>) -> Option<AnyElement> {
    let model = model.filter(|pid| !catalog::is_verified(*pid))?;
    let name = catalog::name(model).unwrap_or(ngine_core::t!("steel.mix.this_model"));
    Some(
        panel_box()
            .child(div().child(name).text_lg())
            .child(warning(ngine_core::t!("steel.mix.unverified")))
            .into_any_element(),
    )
}
