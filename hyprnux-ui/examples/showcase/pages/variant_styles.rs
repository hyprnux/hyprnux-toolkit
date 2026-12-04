//! Shared `--variant N` -> style mappings used by more than one showcase
//! page. Page-local mappings (e.g. Layout's `RecessStyle` 1-5, or Kitchen
//! Sink's own row-density 1/2) stay next to the page that owns that
//! numbering instead — each page's own doc says what its numbers mean.

use hyprnux_ui::theme::LabelWeight;

/// Maps `--variant` to `LabelWeight` — the Text page's meaning for this
/// flag, also applied theme-wide at startup (see `main.rs::ShowcaseApp::new`)
/// so the app's own sidebar reflects it too: `2` = `Regular`; every other
/// value = `Medium`, the shipped default.
pub fn label_weight_for_variant(variant: u8) -> LabelWeight {
    if variant == 2 {
        LabelWeight::Regular
    } else {
        LabelWeight::Medium
    }
}
