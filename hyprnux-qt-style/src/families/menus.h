// Family "menus": 8/11. Menus, menu bar items, tooltips
// Spec: docs/third-party-theming.md, "Which controls does it draw?".
//
// Owns: QMenu: opaque surfacePopup, radius medium, 4px side / 2px top padding (1px
//   border + margin), 1px borderSubtle; items 32 pitch with a 28px highlight,
//   radius 6, textPrimary at 10%;
//   separators in borderSubtle. QMenuBar items (the bar itself is the surfaces
//   family's). QToolTip: opaque, radius small, Thick border, caption text in
//   textTertiary. The popup of a
//   QComboBox (QComboBoxPrivateContainer) is drawn as a menu panel too.
//   The whole panel (fill + border) is painted in PE_PanelMenu, before the items:
//   Qt clips PE_FrameMenu to the four 1px border strips, which would cut a rounded
//   border at the corners. Without an alpha buffer the panel is square.
//   No outside soft shadow: an xdg_popup cannot grow a shadow margin without
//   shifting its anchor, and Hyprland shadows windows, not popups.
// Elements: PE_PanelMenu, PE_FrameMenu, PE_PanelTipLabel, CE_MenuItem, CE_MenuBarItem,
//   CE_MenuScroller, CT_MenuItem, CT_MenuBarItem, PM_MenuHMargin, PM_MenuVMargin,
//   PM_MenuPanelWidth, PM_MenuBarItemSpacing, PM_MenuBarHMargin, PM_MenuBarVMargin,
//   PM_ToolTipLabelFrameWidth, PM_DefaultFrameWidth (combo popup container only).
#pragma once

#include "family.h"

namespace hx {

class MenusFamily final : public Family {
public:
    const char *name() const override { return "menus"; }

    bool drawPrimitive(const HyprnuxStyle &, QStyle::PrimitiveElement, const QStyleOption *, QPainter *,
                       const QWidget *) const override;
    bool drawControl(const HyprnuxStyle &, QStyle::ControlElement, const QStyleOption *, QPainter *,
                     const QWidget *) const override;
    std::optional<int> pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric, const QStyleOption *,
                                   const QWidget *) const override;
    std::optional<QSize> sizeFromContents(const HyprnuxStyle &, QStyle::ContentsType, const QStyleOption *,
                                          const QSize &, const QWidget *) const override;
    void polish(const HyprnuxStyle &, QWidget *) const override;
    void unpolish(const HyprnuxStyle &, QWidget *) const override;
};

const Family &menusFamily();

} // namespace hx
