//! egui Desktop Pet UI, overlays, and dialogs (owned by `rust-pet-ui`).

pub mod dialogs;
pub mod icons;
pub mod live_box;
pub mod pet_widget;
pub mod result_bubble;
pub mod snip_overlay;
pub mod theme;

pub use dialogs::{
    AzureTestStatus, HistoryAction, HistoryDialogState, QuickInputAction, QuickInputState,
    SettingsAction, SettingsDialogState, SettingsTab,
};
pub use icons::{draw_sakura_charm, paint_icon, PiliIcon};
pub use live_box::{LiveBoxAction, LiveBoxState};
pub use pet_widget::{PetAction, PetController};
pub use result_bubble::{
    compute_docked_bubble_pos, BubbleAction, BubbleMode, InPlaceOverlayState, ResultBubbleState,
};
pub use snip_overlay::{SnipEvent, SnipOverlayState};
pub use theme::{
    apply_palette, apply_theme, apply_theme_with_opacity, configure_fonts, font_bold, font_italic,
    font_regular, icon_button, liquid_glass_card_with_caret_shape, liquid_glass_surface_shape,
    pill_toggle, segmented_control, sleek_slider, ThemePalette, UiThemeMode,
};
