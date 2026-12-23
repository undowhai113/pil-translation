//! egui Desktop Pet UI, overlays, and dialogs (owned by `rust-pet-ui`).

pub mod dialogs;
pub mod live_box;
pub mod pet_widget;
pub mod result_bubble;
pub mod snip_overlay;
pub mod theme;

pub use dialogs::{
    AzureTestStatus, HistoryAction, HistoryDialogState, QuickInputAction, QuickInputState,
    SettingsAction, SettingsDialogState, SettingsTab,
};
pub use live_box::{LiveBoxAction, LiveBoxState};
pub use pet_widget::{PetAction, PetController};
pub use result_bubble::{
    compute_docked_bubble_pos, BubbleAction, BubbleMode, InPlaceOverlayState, ResultBubbleState,
};
pub use snip_overlay::{SnipEvent, SnipOverlayState};
pub use theme::{apply_theme, configure_fonts, ThemePalette};
