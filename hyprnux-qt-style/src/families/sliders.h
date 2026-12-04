// Family "sliders": 5. Sliders and progress bars
// Spec: docs/third-party-theming.md, "Which controls does it draw?".
//
// Owns: 4px pill rail, accent fill from the minimum end to the knob, 16px white
//   knob with a borderSubtle hairline (x1.15 on hover, x1.25 with borderFocus
//   while dragging, no shadow), rail = hover overlay; progress bar 6px pill (busy state included, animated
//   with a QVariantAnimation parented to the QProgressBar). QDial stays inherited.
//   The keyboard focus ring is drawn here as a pill around the whole slider (offset 2px), because
//   the slider paints its own focus instead of asking for PE_FrameFocusRect.
// Elements: CC_Slider, CE_ProgressBar(Groove/Contents/Label), CT_Slider,
//   PM_SliderThickness, PM_SliderLength, PM_SliderControlThickness,
//   PM_SliderTickmarkOffset, PM_SliderSpaceAvailable.
//   Geometry is answered here for SC_SliderGroove/Handle/Tickmarks (the rail is
//   inset by the ring width so the ring is never clipped at the ends); progress
//   bar rects (SE_ProgressBar*) stay Breeze's, which already gives a 6px bar.
#pragma once

#include "family.h"

namespace hx {

class SlidersFamily final : public Family {
public:
    const char *name() const override { return "sliders"; }

    bool drawComplexControl(const HyprnuxStyle &, QStyle::ComplexControl, const QStyleOptionComplex *, QPainter *,
                            const QWidget *) const override;
    bool drawControl(const HyprnuxStyle &, QStyle::ControlElement, const QStyleOption *, QPainter *,
                     const QWidget *) const override;
    std::optional<int> pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric, const QStyleOption *,
                                   const QWidget *) const override;
    std::optional<QSize> sizeFromContents(const HyprnuxStyle &, QStyle::ContentsType, const QStyleOption *,
                                          const QSize &, const QWidget *) const override;
    std::optional<QRect> subControlRect(const HyprnuxStyle &, QStyle::ComplexControl, const QStyleOptionComplex *,
                                        QStyle::SubControl, const QWidget *) const override;
};

const Family &slidersFamily();

} // namespace hx
