// Family "scrollbars": 10. Scrollbars
// Spec: docs/third-party-theming.md, "Which controls does it draw?".
//
// Owns: thin pill thumb in borderEmphasis on a transparent groove, wider while the
//   pointer is over the bar (stronger color over the thumb itself and while it is
//   dragged), no arrow buttons. The bar reserves a 12px lane (the thumb rests at
//   6px, 10px on hover) and is NOT transient: Qt's transient mode makes the bar
//   overlay the content without any fade support from the style, which would
//   hide the last pixels of every view.
// Elements: CC_ScrollBar (drawing, sub-control rects, hit testing), PM_ScrollBarExtent,
//   PM_ScrollBarSliderMin, SH_ScrollBar_Transient.
#pragma once

#include "family.h"

namespace hx {

class ScrollbarsFamily final : public Family {
public:
    const char *name() const override { return "scrollbars"; }

    bool drawComplexControl(const HyprnuxStyle &, QStyle::ComplexControl, const QStyleOptionComplex *, QPainter *,
                            const QWidget *) const override;
    std::optional<int> pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric, const QStyleOption *,
                                   const QWidget *) const override;
    std::optional<QRect> subControlRect(const HyprnuxStyle &, QStyle::ComplexControl, const QStyleOptionComplex *,
                                        QStyle::SubControl, const QWidget *) const override;
    std::optional<QStyle::SubControl> hitTestComplexControl(const HyprnuxStyle &, QStyle::ComplexControl,
                                                            const QStyleOptionComplex *, const QPoint &,
                                                            const QWidget *) const override;
    std::optional<int> styleHint(const HyprnuxStyle &, QStyle::StyleHint, const QStyleOption *, const QWidget *,
                                 QStyleHintReturn *) const override;
};

const Family &scrollbarsFamily();

} // namespace hx
