pub mod action_bar;
pub mod app_card;
pub mod app_icon;
pub mod caption_actions_bar;
pub mod category_card;
pub mod code_block;
pub mod data_display;
pub mod disclosure;
pub mod feedback;
pub mod first_fit;
pub mod focus;
pub mod glass_item;
pub mod image_cropper;
pub mod info_tooltip;
pub mod install_button;
pub mod item_icon;
pub mod keycaps;
pub mod layout;
pub mod list_header;
pub mod lists;
pub mod log_view;
pub mod masonry;
pub mod menu_button;
pub mod option_picker;
pub mod page_chip;
pub mod palette_variant_grid;
pub mod popover;
pub mod popover_panel;
pub mod reflow_grid;
pub mod remote_image;
pub mod scrollbar;
pub mod shelf_keys;
pub mod shortcut_field;
pub mod side_sheet;
pub mod slider_field;
pub mod slideshow_preview;
pub mod source_badge;
pub mod surfaces;
pub mod tile_grid;
pub mod tinted_band;
pub mod tooltip;
pub mod virtual_grid;
pub mod window_chrome;

pub mod forms;
pub mod gallery;
pub mod hero;
pub mod icon_library_picker;
mod modal_focus;
pub mod reorderable;
pub mod row_layout;

// P1 — uncomment when implementing
// pub mod data_display_advanced;
// pub mod feedback_advanced;
// pub mod layout_advanced;

// P2 — uncomment when implementing
// pub mod charts;

// Re-exports for convenient access
pub use crate::theme::{Elevation, SurfaceLevel};
pub use action_bar::{
    action_bar, action_bar_clearance, action_bar_height, action_bar_styled, with_action_bar,
    ActionBarStyle, DEFAULT_CAPSULE_WIDTH,
};
pub use app_card::{
    app_card, app_card_feature, app_card_poster, app_card_skeleton, app_card_skeleton_captioned,
    AppCardContent, AppCardOptions, CardLayout,
};
pub use app_icon::{app_icon_fallback, app_icon_fill, app_icon_initial, app_icon_loading};
pub use caption_actions_bar::caption_actions_bar;
pub use category_card::{category_card, category_card_height, CategoryCardOptions};
pub use code_block::{code_block, CodeBlock, CodeBlockAction};
pub use data_display::{
    avatar, avatar_image, badge, device_card, empty_state, empty_state_framed, key_value,
    key_value_key_width, key_value_mono, key_value_vertical, key_value_wrap, key_value_wrap_with,
    list_card, stat_card, stat_card_with_icon, status_indicator,
};
pub use disclosure::{disclosure, disclosure_group};
pub use feedback::{
    alert, alert_action, confirmation_dialog, confirmation_dialog_panel,
    confirmation_dialog_panel_with, dialog, dialog_actions, dialog_actions_styled,
    dialog_confirm_pressed, dialog_panel, dialog_panel_with, escape_pressed, modal_overlay,
    modal_overlay_maybe, modal_overlay_maybe_with, AlertVariant, DialogActionKind,
    DialogActionsStyle, DialogMaterial, DialogOptions, ModalOptions, Veil,
};
pub use first_fit::{first_fit, first_fit_by, Room};
pub use focus::{
    focus_index, focus_into_view, focusable, keyboard_shortcut, navigation, scroll_to_show,
    FocusDirection, Focusable,
};
pub use forms::{
    color_picker, color_picker_disabled, color_swatch, editable_list, editable_list_disabled,
    editable_list_with_labels, editable_list_with_status, EditableListLabels, ListItemStatus,
};
pub use gallery::{
    gallery, gallery_thumbnail_id, gallery_viewer, gallery_viewer_with_labels, GalleryItem,
    GalleryLabels, GalleryOptions, GalleryState, GalleryStep,
};
pub use glass_item::glass_item;
pub use hero::{hero, hero_with_labels, HeroLabels, HeroSlide, HERO_ASPECT_RATIO};
pub use icon_library_picker::{
    icon_library_picker, update as icon_library_picker_update, IconLibraryPickerConfig,
    IconLibraryPickerEvent, IconLibraryPickerOutcome, IconLibraryPickerState,
};
pub use image_cropper::{image_cropper, CropEvent, ImageCrop};
pub use info_tooltip::info_tooltip;
pub use install_button::{
    install_button, install_button_with_labels, InstallButtonLabels, InstallButtonOptions,
    InstallButtonSize, InstallState,
};
pub use item_icon::{item_icon, item_icon_side, ItemIcon};
pub use keycaps::{keycaps, keycaps_styled, keycaps_with_super_style, KeycapsStyle};
pub use layout::{
    app_shell_composed, app_shell_without_sidebar, header_bar, nav_group_header, nav_item,
    nav_item_disabled, nav_item_icon_only, nav_item_icon_only_disabled, nav_item_indented,
    nav_item_indented_with_badge, nav_item_rail, nav_item_rail_disabled, nav_item_rail_tinted,
    nav_item_rail_with, nav_item_rail_with_badge, nav_item_tinted, nav_item_with,
    nav_item_with_badge, nav_section, page, page_fill, page_fill_with_actions_draggable, page_with,
    search_result_row, sidebar, sidebar_compact, sidebar_draggable, sidebar_draggable_with_header,
    sidebar_rail, sidebar_rail_with, sidebar_with_rail, sub_page_header, sub_page_header_styled,
    toolbar, NavItemOptions, NavRailOptions, NavStyle, PageOptions, SearchResultOptions,
    ShellComposition, SidebarRailOptions, SubPageHeaderStyle,
};
pub use list_header::{list_header, list_header_folding};
pub use lists::{
    checklist_row, group_header, group_header_disclosure, group_header_trailing, grouped_list,
    grouped_list_leading, list_row, list_row_disabled, list_row_pressable,
    list_row_pressable_flush, list_row_pressable_selected, list_row_pressable_with,
    list_row_selected, list_row_with, PressableRowOptions, RowLeading, RowOptions, RowTitle,
    RowTone,
};
pub use log_view::{
    log_view, update as log_view_update, LogViewEvent, LogViewLabels, LogViewOutcome, LogViewState,
};
pub use masonry::masonry;
pub use menu_button::{menu_button, menu_button_opened, MenuItem};
pub use option_picker::{
    focus_search, option_picker, search_id, update as option_picker_update, OptionGroup,
    OptionIcon, OptionPickerConfig, OptionPickerEvent, OptionPickerOutcome, OptionPickerState,
    OptionRow, OptionRowStyle,
};
pub use page_chip::page_chip;
pub use palette_variant_grid::{
    palette_variant_grid, palette_variant_grid_disabled, palette_variant_grid_placeholder,
    VariantLabels,
};
pub use popover::{Popover, PopoverAlign, PopoverTrigger};
pub use popover_panel::{next_result, panel_footer, popover_panel, results_panel, PanelOptions};
pub use reflow_grid::{
    reflow_grid, reflow_grid_columns, reflow_grid_with_focus, scroll_into_view, ReflowGridOptions,
};
pub use remote_image::{
    remote_image, remote_image_with_labels, ImageFit, RemoteImageLabels, RemoteImageOptions,
    RemoteImageState,
};
pub use reorderable::{
    reorderable_list, reorderable_list_with, DragState, ReorderLabels, ReorderOptions,
};
pub use row_layout::row_summary;
pub use scrollbar::{
    scroll_offset, themed_scrollable, themed_scrollable_horizontal, themed_scrollable_with_id,
    themed_scrollable_with_id_on_scroll,
};
pub use shelf_keys::shelf_keys;
pub use shortcut_field::{
    shortcut_field, shortcut_field_disabled, shortcut_field_disabled_styled, shortcut_field_styled,
};
pub use side_sheet::{
    side_sheet, side_sheet_header, SheetMaterial, SheetStyle, SheetWidth, SideSheetOptions,
};
pub use slider_field::{
    slider_with_field, update as slider_field_update, SliderFieldConfig, SliderFieldEvent,
    SliderFieldOutcome, SliderFieldState,
};
pub use slideshow_preview::{slideshow_preview, SlideshowPreviewOptions};
pub use source_badge::{
    provenance_badge, provenance_line, source_badge, source_badge_with_tooltip, BadgeIcon,
    Provenance,
};
pub use surfaces::{
    card, raised, recessed, recessed_styled, recessed_styled_radius, section, section_disabled,
    surface, RecessStyle,
};
pub use tile_grid::{
    tile_grid, tile_grid_disabled, tile_grid_placeholder, tile_grid_with_focus, GridTile,
    TileGridOptions, TileMarker, TileMarkerKind,
};
pub use tinted_band::{band_ink, tinted_band, BandInk, BandOptions};
pub use tooltip::{tooltip, tooltip_rich, RichTooltip, TooltipPosition};
pub use virtual_grid::{
    virtual_grid, virtual_list, VirtualGrid, VirtualGridOptions, VirtualListOptions, VirtualScroll,
};
pub use window_chrome::{
    drag_region, resize_frame, resize_frame_when, window_controls_cluster,
    window_controls_cluster_with_labels, window_controls_leading_width, ChromeAction, ChromeConfig,
    ChromeMenuEntryLabels, ChromeMenuLabels, ChromeState, ChromeStyle, ChromeVisibility,
    WindowControlsSide,
};
