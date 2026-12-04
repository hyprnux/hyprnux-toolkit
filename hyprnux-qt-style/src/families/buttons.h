// Family "buttons": 1. Buttons
// Spec: docs/third-party-theming.md, "Which controls does it draw?".
//
// Owns: Push buttons, tool buttons, flat/toolbar buttons.
//   Default = hover-level fill + 1px borderSubtle; suggested (QPushButton::isDefault,
//   or dynamic property `hyprnux-role`=suggested) = accentStrong fill + onAccent
//   text; destructive (QDialogButtonBox destructive role or `hyprnux-role`=
//   destructive) = danger fill. Only the default button is suggested, not every
//   accept/apply role: a box with Ok and Apply would otherwise show two accent
//   buttons. Checked = accentContainer fill. Flat/toolbar: transparent until
//   hover. Height 36 (28 for `hyprnux-size`=small, 32 for auto-raise tool
//   buttons). Radius medium. Keyboard focus is the focus family's ring.
// Elements: PE_PanelButtonCommand, PE_PanelButtonTool, CE_PushButtonBevel,
//   CE_PushButtonLabel (text color of filled buttons), CC_ToolButton (Breeze draws
//   its tool button panel itself, so the panel is drawn here and Breeze only
//   draws arrow and label), CT_PushButton,
//   CT_ToolButton, PM_ToolBarIconSize, PM_ButtonIconSize.
#pragma once

#include "family.h"

namespace hx {

class ButtonsFamily final : public Family {
public:
    const char *name() const override { return "buttons"; }

    bool drawPrimitive(const HyprnuxStyle &, QStyle::PrimitiveElement, const QStyleOption *, QPainter *,
                       const QWidget *) const override;
    bool drawControl(const HyprnuxStyle &, QStyle::ControlElement, const QStyleOption *, QPainter *,
                     const QWidget *) const override;
    bool drawComplexControl(const HyprnuxStyle &, QStyle::ComplexControl, const QStyleOptionComplex *, QPainter *,
                            const QWidget *) const override;
    std::optional<int> pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric, const QStyleOption *,
                                   const QWidget *) const override;
    std::optional<QSize> sizeFromContents(const HyprnuxStyle &, QStyle::ContentsType, const QStyleOption *,
                                          const QSize &, const QWidget *) const override;
};

const Family &buttonsFamily();

// Under secondaryButton "raised", a push button's rect grows by raisedShadowMargin() below
// for the drop shadow, and its panel keeps the flat height above it (all push buttons, so a
// row of them stays aligned). pushButtonPanel() is that panel and, in *radius, its corners:
// a pill for a secondary action, medium otherwise. Elsewhere it is the rect itself.
int raisedShadowMargin(const HyprnuxStyle &style);
QRectF pushButtonPanel(const HyprnuxStyle &style, const QStyleOption *option, const QWidget *widget,
                       const QRectF &rect, qreal *radius);

} // namespace hx
