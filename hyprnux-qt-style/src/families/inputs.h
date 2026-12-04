// Family "inputs": 2/6. Text entries, spin boxes, combo boxes
// Spec: docs/third-party-theming.md, "Which controls does it draw?".
//
// Owns: QLineEdit, QSpinBox/QDoubleSpinBox/QDateTimeEdit with inline -/+ inside one
//   frame laid out [-][value][+], QComboBox (drawn like an entry plus an
//   up/down chevron; editable variant adds a chevron zone). Height 32, radius
//   medium (spin box large), Thick tint, 1px borderSubtle -> borderEmphasis on
//   hover, 2px borderFocus edge inside the frame on focus (no outside ring). The combo popup
//   list is the menus family's business: only the field is styled here.
//   Line edits inside a spin box or an editable combo box draw nothing (the owner
//   draws the single frame).
// Elements: PE_PanelLineEdit, PE_FrameLineEdit, CC_SpinBox, CC_ComboBox,
//   CE_ComboBoxLabel, CT_LineEdit, CT_SpinBox, CT_ComboBox, SE_LineEditContents,
//   SC_SpinBox{Frame,EditField,Up,Down} and SC_ComboBox{Frame,EditField,Arrow}
//   rects. SH_ComboBox_Popup and the popup container are left to Breeze/menus.
#pragma once

#include "family.h"

namespace hx {

class InputsFamily final : public Family {
public:
    const char *name() const override { return "inputs"; }

    bool drawPrimitive(const HyprnuxStyle &, QStyle::PrimitiveElement, const QStyleOption *, QPainter *,
                       const QWidget *) const override;
    bool drawControl(const HyprnuxStyle &, QStyle::ControlElement, const QStyleOption *, QPainter *,
                     const QWidget *) const override;
    bool drawComplexControl(const HyprnuxStyle &, QStyle::ComplexControl, const QStyleOptionComplex *, QPainter *,
                            const QWidget *) const override;
    std::optional<QSize> sizeFromContents(const HyprnuxStyle &, QStyle::ContentsType, const QStyleOption *,
                                          const QSize &, const QWidget *) const override;
    std::optional<QRect> subElementRect(const HyprnuxStyle &, QStyle::SubElement, const QStyleOption *,
                                        const QWidget *) const override;
    std::optional<QRect> subControlRect(const HyprnuxStyle &, QStyle::ComplexControl, const QStyleOptionComplex *,
                                        QStyle::SubControl, const QWidget *) const override;
};

const Family &inputsFamily();

// The spin box or editable combo box that hosts `lineEdit` as its inner
// editor, or nullptr for a standalone line edit.
QWidget *inputOwnerOf(const QWidget *lineEdit);

} // namespace hx
