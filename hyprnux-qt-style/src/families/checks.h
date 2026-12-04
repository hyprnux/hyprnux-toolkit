// Family "checks": 2/3/4. Check boxes, radios, switches
// Spec: docs/third-party-theming.md, "Which controls does it draw?".
//
// Owns: 18px checks (radius small) and radios (circles): checks are accent
//   fill + onAccent mark when on, transparent with a 1.5px borderSubtle (hover
//   borderEmphasis) stroke when off; radios are always transparent, a 1.5px ring
//   (accent when selected) with a 9px accent dot. A QCheckBox with the dynamic
//   property `hyprnux-switch` = true is drawn as a switch: pill track 40x20, no
//   border, toggleOff when off, accent when on, 12px white knob inset 4px, no
//   shadow, no hover state.
//   Indicator geometry is ours (indicator on the leading edge, vertically
//   centered, 8px to the label) so Breeze's metrics do not leak in.
// Elements: CE_CheckBox and CE_RadioButton (QCommonStyle lays the label out with
//   Breeze's rects, not ours), PE_IndicatorCheckBox, PE_IndicatorRadioButton, PE_IndicatorItemViewItemCheck,
//   CT_CheckBox, CT_RadioButton, SE_CheckBoxIndicator, SE_CheckBoxContents,
//   SE_RadioButtonIndicator, SE_RadioButtonContents, PM_IndicatorWidth/Height,
//   PM_ExclusiveIndicatorWidth/Height, PM_CheckBoxLabelSpacing,
//   PM_RadioButtonLabelSpacing.
//   PE_IndicatorMenuCheckMark is left to the menus family. The focus ring of a
//   check box goes around its indicator (focus family, via indicatorRect()).
#pragma once

#include "family.h"

namespace hx {

class ChecksFamily final : public Family {
public:
    const char *name() const override { return "checks"; }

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

const Family &checksFamily();

// Whether `widget` is a check box drawn as a switch (`hyprnux-switch`).
bool isSwitch(const QWidget *widget);

} // namespace hx
