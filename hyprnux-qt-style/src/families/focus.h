// Family "focus": Keyboard focus ring (all families)
// Spec: docs/third-party-theming.md, "Which controls does it draw?".
//
// Owns: 2px ring in borderFocus, offset 2px, following the control's radius.
//   A widget cannot paint outside its own rect, so the ring lives in a
//   QFocusFrame around the control (the frame Breeze creates for keyboard focus
//   on buttons and checks). CE_FocusFrame draws it;
//   PM_FocusFrame{H,V}Margin (asked without a widget) reserves the 4px it needs.
//   Radius comes from the target: buttons and radios medium, check boxes small
//   (both around the whole widget, label included), switches round around the
//   track. Entries, spin boxes and combos get no ring (2px inside edge, inputs
//   family); sliders draw their own pill ring.
//   PE_FrameFocusRect is left for item-like elements (list rows, tabs): a 2px ring
//   inside the given rect, only while the window is in keyboard-navigation mode;
//   widgets that have a frame ring get nothing there. Other families do not draw
//   focus themselves.
// Elements: PE_FrameFocusRect, CE_FocusFrame, PM_FocusFrameHMargin/VMargin.
#pragma once

#include "family.h"

namespace hx {

class FocusFamily final : public Family {
public:
    const char *name() const override { return "focus"; }

    bool drawPrimitive(const HyprnuxStyle &, QStyle::PrimitiveElement, const QStyleOption *, QPainter *,
                       const QWidget *) const override;
    bool drawControl(const HyprnuxStyle &, QStyle::ControlElement, const QStyleOption *, QPainter *,
                     const QWidget *) const override;
    std::optional<int> pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric, const QStyleOption *,
                                   const QWidget *) const override;
    void polish(const HyprnuxStyle &, QWidget *) const override;
    void unpolish(const HyprnuxStyle &, QWidget *) const override;
};

const Family &focusFamily();

} // namespace hx
