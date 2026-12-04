// Family "surfaces": Surfaces table (window/Thin/Regular/Thick), frames, group boxes
// Spec: docs/third-party-theming.md, "Which controls does it draw?".
//
// Owns: Tier fills that are not a control. Toolbars, menu bars, status bars and
//   docked dock widgets are Thin: WA_StyledBackground makes Qt ask PE_Widget,
//   answered with the Thin tint in Source mode (density, not an opaque fill, and
//   never stacked on the window's own tint). QAbstractScrollArea frames are the
//   Regular card: a rounded medium-radius panel with a 1px borderSubtle edge.
//   The frame is inset by ~0.3 x radius so the square viewport never leaves the
//   rounded shape; the card fill is painted around the viewport (never under it)
//   in the viewport's own background color, so alphas do not compound. Keyboard
//   focus of a text edit is a 2px inner borderFocus ring. Breeze's frame shadow
//   widgets are switched off by moving the frame to Raised. NoFrame views inside
//   a dock take the dock's Thin tint (viewport autofill off). Group boxes are a
//   faint hover-level card; status bar items and floating-dock frames are flat.
//   Breeze's rule for which scroll areas get a frame at all (none in main
//   windows and docks) is kept, with one exception: KItemListContainer (the
//   item view of Dolphin, a KDE framework class, isFrameworkContentView() in
//   surfaces.cpp) outside a dock is framed and turned into the same card, its
//   QGraphicsView getting the card fill as its background brush because
//   nothing else fills below the items. The top-level PE_Widget background and the
//   dialog Thick tint are done by the core (style.cpp), not here.
// Elements: PE_Widget (Thin widgets only), PE_Frame, PE_FrameGroupBox,
//   PE_FrameStatusBarItem, PE_FrameDockWidget, PE_PanelScrollAreaCorner,
//   PE_PanelToolBar, PE_PanelMenuBar, PM_DefaultFrameWidth (scroll areas),
//   PM_ToolBarItemSpacing, PM_ToolBarItemMargin.
#pragma once

#include "family.h"

namespace hx {

class SurfacesFamily final : public Family {
public:
    const char *name() const override { return "surfaces"; }

    bool drawPrimitive(const HyprnuxStyle &, QStyle::PrimitiveElement, const QStyleOption *, QPainter *,
                       const QWidget *) const override;
    bool drawControl(const HyprnuxStyle &, QStyle::ControlElement, const QStyleOption *, QPainter *,
                     const QWidget *) const override;
    std::optional<int> pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric, const QStyleOption *,
                                   const QWidget *) const override;
    void polish(const HyprnuxStyle &, QWidget *) const override;
    void unpolish(const HyprnuxStyle &, QWidget *) const override;
};

const Family &surfacesFamily();

} // namespace hx
