// Family "tabs": 7. Tabs and segmented controls
// Spec: docs/third-party-theming.md, "Which controls does it draw?".
//
// Owns: hyprnux-ui segmented controls: no container, medium-radius segments that
//   touch, the selected one a solid accentStrong button with onAccent text, the
//   others ghost (hover/pressed overlays), caption-size labels, no underline
//   indicators. Covers QTabBar (also document mode), closable tabs and the
//   QTabWidget pane frame (a Regular card; none in document mode).
//   Text and icons are laid out and drawn by Breeze (with an option copy that has
//   the focus flag cleared and the text color set), so vertical tabs and icons keep
//   working; the keyboard focus ring hugs the selected segment (offset 0: a tab bar
//   clips to its own rect, there is no room for the 2px offset).
// Elements: CE_TabBarTabShape/Label, PE_FrameTabBarBase, PE_FrameTabWidget,
//   PE_IndicatorTabClose, PE_IndicatorTabTear, CT_TabBarTab, CT_TabWidget,
//   SE_TabWidgetTabBar/Pane/TabContents/LeftCorner/RightCorner,
//   SE_TabBarTabLeftButton/RightButton, PM_TabBarTabHSpace/VSpace, PM_TabBarBaseHeight/
//   Overlap, PM_TabBarTabOverlap, PM_TabBarTabShiftHorizontal/Vertical.
#pragma once

#include "family.h"

namespace hx {

class TabsFamily final : public Family {
public:
    const char *name() const override { return "tabs"; }

    bool drawPrimitive(const HyprnuxStyle &, QStyle::PrimitiveElement, const QStyleOption *, QPainter *,
                       const QWidget *) const override;
    bool drawControl(const HyprnuxStyle &, QStyle::ControlElement, const QStyleOption *, QPainter *,
                     const QWidget *) const override;
    std::optional<int> pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric, const QStyleOption *,
                                   const QWidget *) const override;
    std::optional<QSize> sizeFromContents(const HyprnuxStyle &, QStyle::ContentsType, const QStyleOption *,
                                          const QSize &, const QWidget *) const override;
    std::optional<QRect> subElementRect(const HyprnuxStyle &, QStyle::SubElement, const QStyleOption *,
                                        const QWidget *) const override;
};

const Family &tabsFamily();

} // namespace hx
