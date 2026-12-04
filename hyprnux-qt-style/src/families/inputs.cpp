#include "inputs.h"

#include "glyph.h"
#include "paint.h"
#include "style.h"

#include <QAbstractSpinBox>
#include <QApplication>
#include <QComboBox>
#include <QLineEdit>
#include <QPainter>
#include <QPainterPath>
#include <QStyleOptionComboBox>
#include <QStyleOptionFrame>
#include <QStyleOptionSpinBox>

#include <algorithm>
#include <cmath>

namespace hx {

namespace {

constexpr int kTextPad = 8;      // text inset from the frame edge
constexpr int kSpinButtonWidth = 32;
constexpr int kSpinTextPad = 8;  // between a divider and the value
constexpr int kSpinDividerInset = 8;
constexpr int kComboArrowWidth = 28;
constexpr int kComboLabelGap = 6;
constexpr int kGlyphSize = 10;
constexpr int kFocusWidth = 2;

// Owner of the line edit that has focus (or the widget itself).
bool hasInputFocus(const QStyleOption *option, const QWidget *widget)
{
    if (option->state & QStyle::State_HasFocus)
        return true;
    const QWidget *focus = QApplication::focusWidget();
    return widget && focus && (focus == widget || widget->isAncestorOf(focus));
}

// One frame for every entry: Thick tint, 1px border_subtle (border_emphasis on
// hover), a 2px border_focus edge inside the frame on focus. `edge` overrides the
// idle/hover border (spin boxes keep a fixed Thick border).
void drawField(const HyprnuxStyle &style, QPainter *painter, const QRectF &r, bool enabled, bool hovered, bool focused,
               const QWidget *widget, Radius radius = Radius::Medium, const QColor &edge = QColor())
{
    const ModeColors &c = style.colors();
    QColor fill = style.surface(Tier::Thick, HyprnuxStyle::isTranslucent(widget));
    QColor stroke = edge.isValid() ? edge : (hovered ? c.borderEmphasis : c.borderSubtle);
    if (!enabled)
        fill = paint::scaleAlpha(fill, 0.6);
    const qreal rad = style.radius(radius);
    paint::fillRoundedRect(painter, r, rad, fill);
    paint::strokeRoundedRect(painter, r, rad, stroke);
    if (enabled && focused)
        paint::strokeRoundedRect(painter, r, rad, c.borderFocus, kFocusWidth);
}

QRect visual(const QStyleOption *option, const QRect &r)
{
    return QStyle::visualRect(option->direction, option->rect, r);
}

// --- spin box geometry (logical LTR, mirrored by visual()): [ - ][ value ][ + ]

QRect spinButton(const QStyleOptionSpinBox *o, bool up)
{
    const int x = up ? o->rect.width() - kSpinButtonWidth : 0;
    return QRect(x, 0, kSpinButtonWidth, o->rect.height()).translated(o->rect.topLeft());
}

QRect spinEditField(const QStyleOptionSpinBox *o)
{
    const bool buttons = o->buttonSymbols != QAbstractSpinBox::NoButtons;
    const int pad = o->frame ? (buttons ? kSpinTextPad : kTextPad) : 2;
    const int left = buttons ? kSpinButtonWidth : 0;
    const int right = o->rect.width() - (buttons ? kSpinButtonWidth : 0);
    return QRect(left + pad, 0, qMax(0, right - left - 2 * pad), o->rect.height()).translated(o->rect.topLeft());
}

// --- combo box geometry

QRect comboArrow(const QStyleOptionComboBox *o)
{
    return QRect(o->rect.right() + 1 - kComboArrowWidth, o->rect.top(), kComboArrowWidth, o->rect.height());
}

QRect comboEditField(const QStyleOptionComboBox *o)
{
    const int pad = o->editable ? kTextPad : 12;
    const int right = comboArrow(o).left() - (o->editable ? 2 : kComboLabelGap);
    return QRect(o->rect.left() + pad, o->rect.top(), qMax(0, right - o->rect.left() - pad), o->rect.height());
}

void drawSpinBox(const HyprnuxStyle &style, const QStyleOptionSpinBox *o, QPainter *painter, const QWidget *widget)
{
    const ModeColors &c = style.colors();
    const bool enabled = o->state & QStyle::State_Enabled;
    const bool hovered = enabled && (o->state & QStyle::State_MouseOver);
    const bool buttons = o->buttonSymbols != QAbstractSpinBox::NoButtons;
    if (o->frame) {
        // Thick surface border: midpoint of subtle and emphasis, no hover swap.
        drawField(style, painter, o->rect, enabled, false, hasInputFocus(o, widget), widget, Radius::Large,
                  paint::blend(c.borderSubtle, c.borderEmphasis, 0.5));
    }
    if (!buttons)
        return;

    const qreal frameRadius = style.radius(Radius::Large);
    for (const bool up : {false, true}) {
        const QStyle::SubControl sc = up ? QStyle::SC_SpinBoxUp : QStyle::SC_SpinBoxDown;
        const QRect zone = style.subControlRect(QStyle::CC_SpinBox, o, sc, widget);
        const bool stepEnabled = enabled && (o->stepEnabled & (up ? QAbstractSpinBox::StepUpEnabled
                                                                  : QAbstractSpinBox::StepDownEnabled));
        const bool over = stepEnabled && hovered && (o->activeSubControls & sc);
        const bool pressed = over && (o->state & QStyle::State_Sunken);
        if (pressed || over) {
            // The cell is square; the frame's rounded corners clip its outer edge.
            QPainterPath clip;
            clip.addRoundedRect(paint::alignToPixels(QRectF(o->rect), paint::deviceRatio(painter)),
                                frameRadius, frameRadius);
            painter->save();
            painter->setRenderHint(QPainter::Antialiasing, true);
            painter->setClipPath(clip, Qt::IntersectClip);
            painter->fillRect(paint::alignToPixels(QRectF(zone), paint::deviceRatio(painter)),
                              pressed ? c.pressed : c.hover);
            painter->restore();
        }
        const QColor glyphColor = stepEnabled ? c.textPrimary : c.textDisabled;
        if (up)
            glyph::plus(painter, QRectF(zone).center(), kGlyphSize, glyphColor);
        else
            glyph::minus(painter, QRectF(zone).center(), kGlyphSize, glyphColor);

        // 1px divider between the cell and the value, inset from top and bottom.
        const qreal dpr = paint::deviceRatio(painter);
        const qreal t = std::max<qreal>(1.0, std::round(dpr)) / dpr;
        const bool cellOnLeft = (zone.center().x() < o->rect.center().x());
        const qreal x = cellOnLeft ? zone.right() + 1 - t : zone.left();
        painter->fillRect(paint::alignToPixels(QRectF(x, zone.top() + kSpinDividerInset, t,
                                                      std::max(0, zone.height() - 2 * kSpinDividerInset)), dpr),
                          enabled ? c.borderSubtle : paint::disabled(c.borderSubtle));
    }
}

void drawComboBox(const HyprnuxStyle &style, const QStyleOptionComboBox *o, QPainter *painter, const QWidget *widget)
{
    const ModeColors &c = style.colors();
    const bool enabled = o->state & QStyle::State_Enabled;
    const bool hovered = enabled && (o->state & QStyle::State_MouseOver);
    const bool pressed = enabled && (o->state & (QStyle::State_Sunken | QStyle::State_On));
    const QRect arrow = style.subControlRect(QStyle::CC_ComboBox, o, QStyle::SC_ComboBoxArrow, widget);

    QColor chevron = c.textDisabled;
    if (o->frame)
        drawField(style, painter, o->rect, enabled, hovered, o->editable && hasInputFocus(o, widget), widget);
    if (o->editable) {
        // The arrow zone is its own hit target next to the text field.
        const bool over = hovered && (o->activeSubControls & QStyle::SC_ComboBoxArrow);
        const QRectF pill = QRectF(arrow).adjusted(1, 4, -3, -4);
        if (pressed && over)
            paint::overlay(painter, pill, style.radius(Radius::Small), c.pressed);
        else if (over)
            paint::overlay(painter, pill, style.radius(Radius::Small), c.hover);
        if (over)
            chevron = c.textPrimary;
    }
    glyph::chevronUpDown(painter, QRectF(arrow).center(), kGlyphSize, chevron);
}

} // namespace

QWidget *inputOwnerOf(const QWidget *lineEdit)
{
    if (!lineEdit)
        return nullptr;
    QWidget *parent = lineEdit->parentWidget();
    if (qobject_cast<QAbstractSpinBox *>(parent))
        return parent;
    if (auto *combo = qobject_cast<QComboBox *>(parent); combo && combo->isEditable())
        return parent;
    return nullptr;
}

bool InputsFamily::drawPrimitive(const HyprnuxStyle &style, QStyle::PrimitiveElement element,
                                 const QStyleOption *option, QPainter *painter, const QWidget *widget) const
{
    if (element != QStyle::PE_PanelLineEdit && element != QStyle::PE_FrameLineEdit)
        return false;
    if (inputOwnerOf(widget))
        return true;

    const auto *frame = qstyleoption_cast<const QStyleOptionFrame *>(option);
    const bool hasFrame = !frame || frame->lineWidth > 0;
    const bool enabled = option->state & QStyle::State_Enabled;
    const bool hovered = option->state & QStyle::State_MouseOver;
    if (element == QStyle::PE_FrameLineEdit) {
        if (hasFrame)
            paint::strokeRoundedRect(painter, option->rect, style.radius(Radius::Medium), style.colors().borderSubtle);
        return true;
    }
    if (hasFrame)
        drawField(style, painter, option->rect, enabled, hovered, hasInputFocus(option, widget), widget);
    else
        painter->fillRect(option->rect, option->palette.brush(QPalette::Base)); // delegate editors
    return true;
}

bool InputsFamily::drawControl(const HyprnuxStyle &style, QStyle::ControlElement element, const QStyleOption *option,
                               QPainter *painter, const QWidget *widget) const
{
    if (element != QStyle::CE_ComboBoxLabel)
        return false;
    const auto *o = qstyleoption_cast<const QStyleOptionComboBox *>(option);
    if (!o)
        return false;
    if (o->editable)
        return true; // the inner line edit paints the text

    const bool enabled = o->state & QStyle::State_Enabled;
    QRect rect = style.subControlRect(QStyle::CC_ComboBox, o, QStyle::SC_ComboBoxEditField, widget);
    const bool rtl = o->direction == Qt::RightToLeft;
    if (!o->currentIcon.isNull()) {
        const QSize iconSize = o->iconSize.isValid() ? o->iconSize : QSize(metrics::iconSize, metrics::iconSize);
        const QIcon::Mode mode = enabled ? QIcon::Normal : QIcon::Disabled;
        const QPixmap pixmap = paint::iconPixmap(o->currentIcon, iconSize, paint::deviceRatio(painter), mode);
        QRect iconRect = rect;
        iconRect.setWidth(iconSize.width());
        if (rtl)
            iconRect.moveRight(rect.right());
        style.drawItemPixmap(painter, iconRect, Qt::AlignVCenter | Qt::AlignHCenter, pixmap);
        const int used = iconSize.width() + 6;
        if (rtl)
            rect.setRight(rect.right() - used);
        else
            rect.setLeft(rect.left() + used);
    }
    if (!o->currentText.isEmpty()) {
        const QString text = o->fontMetrics.elidedText(o->currentText, Qt::ElideRight, rect.width());
        style.drawItemText(painter, rect, Qt::AlignVCenter | (rtl ? Qt::AlignRight : Qt::AlignLeft) | Qt::TextSingleLine,
                           o->palette, enabled, text, QPalette::ButtonText);
    }
    return true;
}

bool InputsFamily::drawComplexControl(const HyprnuxStyle &style, QStyle::ComplexControl control,
                                      const QStyleOptionComplex *option, QPainter *painter, const QWidget *widget) const
{
    if (control == QStyle::CC_SpinBox) {
        if (const auto *o = qstyleoption_cast<const QStyleOptionSpinBox *>(option)) {
            drawSpinBox(style, o, painter, widget);
            return true;
        }
    } else if (control == QStyle::CC_ComboBox) {
        if (const auto *o = qstyleoption_cast<const QStyleOptionComboBox *>(option)) {
            drawComboBox(style, o, painter, widget);
            return true;
        }
    }
    return false;
}

std::optional<QSize> InputsFamily::sizeFromContents(const HyprnuxStyle &, QStyle::ContentsType type,
                                                    const QStyleOption *option, const QSize &contents,
                                                    const QWidget *) const
{
    switch (type) {
    case QStyle::CT_LineEdit: {
        const auto *frame = qstyleoption_cast<const QStyleOptionFrame *>(option);
        if (frame && frame->lineWidth == 0)
            return std::nullopt;
        return QSize(contents.width() + 2 * kTextPad, qMax(metrics::inputHeight, contents.height() + 10));
    }
    case QStyle::CT_SpinBox: {
        const auto *o = qstyleoption_cast<const QStyleOptionSpinBox *>(option);
        if (!o)
            return std::nullopt;
        const bool buttons = o->buttonSymbols != QAbstractSpinBox::NoButtons;
        const int pad = o->frame ? (buttons ? kSpinTextPad : kTextPad) : 2;
        return QSize(contents.width() + 2 * pad + (buttons ? 2 * kSpinButtonWidth : 0),
                     o->frame ? qMax(metrics::inputHeight, contents.height() + 4) : contents.height());
    }
    case QStyle::CT_ComboBox: {
        const auto *o = qstyleoption_cast<const QStyleOptionComboBox *>(option);
        if (!o)
            return std::nullopt;
        const int pad = o->editable ? kTextPad : 12;
        const int gap = o->editable ? 2 : kComboLabelGap;
        return QSize(contents.width() + pad + gap + kComboArrowWidth,
                     o->frame ? qMax(metrics::inputHeight, contents.height() + 10) : contents.height());
    }
    default:
        return std::nullopt;
    }
}

std::optional<QRect> InputsFamily::subElementRect(const HyprnuxStyle &, QStyle::SubElement element,
                                                  const QStyleOption *option, const QWidget *widget) const
{
    if (element != QStyle::SE_LineEditContents)
        return std::nullopt;
    const auto *frame = qstyleoption_cast<const QStyleOptionFrame *>(option);
    if (!frame || frame->lineWidth == 0 || inputOwnerOf(widget))
        return std::nullopt;
    return option->rect.adjusted(kTextPad, 0, -kTextPad, 0);
}

std::optional<QRect> InputsFamily::subControlRect(const HyprnuxStyle &, QStyle::ComplexControl control,
                                                  const QStyleOptionComplex *option, QStyle::SubControl sub,
                                                  const QWidget *) const
{
    if (control == QStyle::CC_SpinBox) {
        const auto *o = qstyleoption_cast<const QStyleOptionSpinBox *>(option);
        if (!o)
            return std::nullopt;
        switch (sub) {
        case QStyle::SC_SpinBoxFrame:
            return o->rect;
        case QStyle::SC_SpinBoxEditField:
            return visual(o, spinEditField(o));
        case QStyle::SC_SpinBoxUp:
            return visual(o, spinButton(o, true));
        case QStyle::SC_SpinBoxDown:
            return visual(o, spinButton(o, false));
        default:
            return std::nullopt;
        }
    }
    if (control == QStyle::CC_ComboBox) {
        const auto *o = qstyleoption_cast<const QStyleOptionComboBox *>(option);
        if (!o)
            return std::nullopt;
        switch (sub) {
        case QStyle::SC_ComboBoxFrame:
            return o->rect;
        case QStyle::SC_ComboBoxEditField:
            return visual(o, comboEditField(o));
        case QStyle::SC_ComboBoxArrow:
            return visual(o, comboArrow(o));
        default:
            return std::nullopt; // SC_ComboBoxListBoxPopup stays with Breeze
        }
    }
    return std::nullopt;
}

const Family &inputsFamily()
{
    static const InputsFamily family;
    return family;
}

} // namespace hx
