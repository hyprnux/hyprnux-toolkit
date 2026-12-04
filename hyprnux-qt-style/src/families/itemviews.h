// Family "itemviews": 9/12. List, tree, table selection and headers
// Spec: docs/third-party-theming.md, "Which controls does it draw?".
//
// Owns: Selection = an accentContainer pill (radius medium as hyprnux-ui's
//   nav_button_style, inset from the row edges) with primary text, hover = hover overlay in the same pill. In a
//   multi-column row the cells of one row draw one continuous pill
//   (QStyleOptionViewItem::viewItemPosition: rounded at the start of the first
//   cell and at the end of the last). Table cells are square. Inactive windows
//   show the selection in the neutral pressed overlay. Alternate rows are a
//   hover-level band. QHeaderView rows are flat with textSecondary labels, a 1px
//   borderSubtle bottom line and short vertical dividers, no gradients. Branch
//   indicators are chevrons (no tree lines).
//   Qt Quick delegates (qqc2-desktop-style) get a solid pill in their Kirigami
//   theme's highlightColor (accentStrong from our schemes): Kirigami writes their
//   selected text in the matching highlightedTextColor (onAccent).
//   Row content is padded so text and icons sit inside the pill; rows are at
//   least 32 high.
//   Keyboard focus on the current item is the focus family's; this family does
//   not answer PM_FocusFrameHMargin/VMargin (the item text margin follows it).
// Elements: PE_PanelItemViewItem, PE_PanelItemViewRow, PE_IndicatorBranch,
//   PE_IndicatorHeaderArrow, CE_HeaderSection, CE_HeaderLabel, CE_HeaderEmptyArea,
//   CT_ItemViewItem, CT_HeaderSection, SE_ItemViewItemText/Decoration/CheckIndicator,
//   PM_HeaderDefaultSectionSizeVertical, SH_Table_GridLineColor (borderSubtle).
//   Header views stop autofilling their viewport so they sit flat on the card
//   behind them.
#pragma once

#include "family.h"

namespace hx {

class ItemviewsFamily final : public Family {
public:
    const char *name() const override { return "itemviews"; }

    bool drawPrimitive(const HyprnuxStyle &, QStyle::PrimitiveElement, const QStyleOption *, QPainter *,
                       const QWidget *) const override;
    bool drawControl(const HyprnuxStyle &, QStyle::ControlElement, const QStyleOption *, QPainter *,
                     const QWidget *) const override;
    std::optional<int> pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric, const QStyleOption *,
                                   const QWidget *) const override;
    std::optional<QSize> sizeFromContents(const HyprnuxStyle &, QStyle::ContentsType, const QStyleOption *,
                                          const QSize &, const QWidget *) const override;
    std::optional<int> styleHint(const HyprnuxStyle &, QStyle::StyleHint, const QStyleOption *, const QWidget *,
                                 QStyleHintReturn *) const override;
    std::optional<QRect> subElementRect(const HyprnuxStyle &, QStyle::SubElement, const QStyleOption *,
                                        const QWidget *) const override;
    void polish(const HyprnuxStyle &, QWidget *) const override;
    void unpolish(const HyprnuxStyle &, QWidget *) const override;
};

const Family &itemviewsFamily();

} // namespace hx
