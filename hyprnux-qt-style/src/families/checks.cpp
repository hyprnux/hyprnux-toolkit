#include "checks.h"

#include "glyph.h"
#include "paint.h"
#include "style.h"

#include <QAbstractButton>
#include <QPainter>
#include <QStyleOptionButton>

namespace hx {

namespace {

constexpr int kLabelSpacing = 8;
constexpr int kMinHeight = 24;
constexpr int kKnobInset = 4;

enum class Kind { Check, Radio, Switch };

Kind kindOf(QStyle::PrimitiveElement element, const QWidget *widget)
{
    if (element == QStyle::PE_IndicatorRadioButton)
        return Kind::Radio;
    return isSwitch(widget) ? Kind::Switch : Kind::Check;
}

QSize indicatorSize(Kind kind)
{
    if (kind == Kind::Switch)
        return {metrics::switchWidth, metrics::switchHeight};
    return {metrics::checkSize, metrics::checkSize};
}

QRect centered(const QRect &within, const QSize &size)
{
    return QRect(within.center() - QPoint((size.width() - 1) / 2, (size.height() - 1) / 2), size);
}

void drawSwitch(const HyprnuxStyle &style, const QStyleOption *option, QPainter *painter, const QRectF &r)
{
    const ModeColors &c = style.colors();
    const bool enabled = option->state & QStyle::State_Enabled;
    const bool on = option->state & QStyle::State_On;
    const qreal radius = r.height() / 2;

    // No track border, no hover or pressed state (hyprnux-ui toggler_style).
    QColor track = on ? c.accentGlyphFill : c.toggleOff;
    if (!enabled)
        track = paint::disabled(track);
    paint::fillRoundedRect(painter, r, radius, track);

    // The knob sits on the trailing side when on; RTL mirrors it.
    const qreal d = r.height() - 2 * kKnobInset;
    const bool trailingRight = (option->direction != Qt::RightToLeft);
    const bool right = on == trailingRight;
    const qreal x = right ? r.right() - kKnobInset - d : r.left() + kKnobInset;
    const QRectF knob(x, r.top() + kKnobInset, d, d);
    paint::fillRoundedRect(painter, knob, d / 2, enabled ? QColor(Qt::white) : paint::disabled(QColor(Qt::white)));
    // A white knob on the light grey track needs a hairline to read.
    if (!on && !style.isDark())
        paint::strokeRoundedRect(painter, knob, d / 2, enabled ? c.borderEmphasis : paint::disabled(c.borderEmphasis));
}

void drawIndicator(const HyprnuxStyle &style, const QStyleOption *option, QPainter *painter, const QWidget *widget,
                   Kind kind)
{
    const QRect rect = centered(option->rect, indicatorSize(kind));
    if (kind == Kind::Switch) {
        drawSwitch(style, option, painter, rect);
        return;
    }

    const ModeColors &c = style.colors();
    const bool enabled = option->state & QStyle::State_Enabled;
    const bool on = option->state & QStyle::State_On;
    const bool partial = option->state & QStyle::State_NoChange;
    const bool active = on || partial;
    const bool hovered = enabled && (option->state & QStyle::State_MouseOver);
    Q_UNUSED(widget)

    const QRectF r = rect;
    constexpr qreal kRing = 1.5;
    if (kind == Kind::Radio) {
        // Always transparent: an accent ring and an accent dot when selected.
        QColor ring = on ? c.accent : (hovered ? c.borderEmphasis : c.borderSubtle);
        if (!enabled)
            ring = paint::disabled(ring);
        paint::strokeRoundedRect(painter, r, r.height() / 2.0, ring, kRing);
        if (on) {
            const qreal dot = metrics::checkSize / 2.0;
            paint::fillRoundedRect(painter, QRectF(r.center().x() - dot / 2, r.center().y() - dot / 2, dot, dot),
                                   dot / 2, enabled ? c.accent : paint::disabled(c.accent));
        }
        return;
    }

    const qreal radius = style.radius(Radius::Small);
    if (!active) {
        QColor stroke = hovered ? c.borderEmphasis : c.borderSubtle;
        if (!enabled)
            stroke = paint::disabled(stroke);
        paint::strokeRoundedRect(painter, r, radius, stroke, kRing);
        return;
    }
    QColor fill = c.accentGlyphFill;
    QColor mark = c.onAccent;
    if (!enabled) {
        fill = paint::scaleAlpha(fill, 0.35);
        mark = paint::scaleAlpha(mark, 0.6);
    } else if (hovered) {
        fill = paint::mixToward(fill, style.isDark() ? QColor(Qt::white) : QColor(Qt::black), 0.12);
    }
    paint::fillRoundedRect(painter, r, radius, fill);
    if (partial) {
        glyph::minus(painter, r.center(), 8, mark);
    } else {
        glyph::checkMark(painter, r, mark);
    }
}

// Indicator rect of a check box / radio inside `option->rect`, leading edge.
QRect indicatorRectFor(const QStyleOption *option, Kind kind)
{
    const QSize size = indicatorSize(kind);
    const QRect r = option->rect;
    const QRect ind(r.left(), r.top() + (r.height() - size.height()) / 2, size.width(), size.height());
    return QStyle::visualRect(option->direction, r, ind);
}

} // namespace

bool isSwitch(const QWidget *widget)
{
    return widget && widget->property("hyprnux-switch").toBool();
}

bool ChecksFamily::drawPrimitive(const HyprnuxStyle &style, QStyle::PrimitiveElement element,
                                 const QStyleOption *option, QPainter *painter, const QWidget *widget) const
{
    switch (element) {
    case QStyle::PE_IndicatorCheckBox:
    case QStyle::PE_IndicatorRadioButton:
        drawIndicator(style, option, painter, widget, kindOf(element, widget));
        return true;
    case QStyle::PE_IndicatorItemViewItemCheck:
        drawIndicator(style, option, painter, nullptr, Kind::Check);
        return true;
    default:
        return false;
    }
}

bool ChecksFamily::drawControl(const HyprnuxStyle &style, QStyle::ControlElement element, const QStyleOption *option,
                               QPainter *painter, const QWidget *widget) const
{
    const bool check = element == QStyle::CE_CheckBox;
    if (!check && element != QStyle::CE_RadioButton)
        return false;
    const auto *button = qstyleoption_cast<const QStyleOptionButton *>(option);
    if (!button)
        return false;
    // QCommonStyle would place the label with Breeze's contents rect (its own
    // indicator size): lay both out here. The focus ring is a QFocusFrame.
    QStyleOptionButton sub(*button);
    sub.rect = style.subElementRect(check ? QStyle::SE_CheckBoxIndicator : QStyle::SE_RadioButtonIndicator, button, widget);
    style.drawPrimitive(check ? QStyle::PE_IndicatorCheckBox : QStyle::PE_IndicatorRadioButton, &sub, painter, widget);
    sub.rect = style.subElementRect(check ? QStyle::SE_CheckBoxContents : QStyle::SE_RadioButtonContents, button, widget);
    style.drawControl(check ? QStyle::CE_CheckBoxLabel : QStyle::CE_RadioButtonLabel, &sub, painter, widget);
    return true;
}

std::optional<int> ChecksFamily::pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric metric, const QStyleOption *,
                                             const QWidget *widget) const
{
    switch (metric) {
    case QStyle::PM_IndicatorWidth:
        return indicatorSize(isSwitch(widget) ? Kind::Switch : Kind::Check).width();
    case QStyle::PM_IndicatorHeight:
        return indicatorSize(isSwitch(widget) ? Kind::Switch : Kind::Check).height();
    case QStyle::PM_ExclusiveIndicatorWidth:
    case QStyle::PM_ExclusiveIndicatorHeight:
        return metrics::checkSize;
    case QStyle::PM_CheckBoxLabelSpacing:
    case QStyle::PM_RadioButtonLabelSpacing:
        return kLabelSpacing;
    default:
        return std::nullopt;
    }
}

std::optional<QSize> ChecksFamily::sizeFromContents(const HyprnuxStyle &, QStyle::ContentsType type,
                                                    const QStyleOption *, const QSize &contents,
                                                    const QWidget *widget) const
{
    if (type != QStyle::CT_CheckBox && type != QStyle::CT_RadioButton)
        return std::nullopt;
    const Kind kind = type == QStyle::CT_RadioButton ? Kind::Radio : (isSwitch(widget) ? Kind::Switch : Kind::Check);
    const QSize ind = indicatorSize(kind);
    const bool hasContents = contents.width() > 0;
    return QSize(ind.width() + (hasContents ? kLabelSpacing + contents.width() : 0),
                 qMax(kMinHeight, qMax(ind.height(), contents.height()) + 6));
}

std::optional<QRect> ChecksFamily::subElementRect(const HyprnuxStyle &, QStyle::SubElement element,
                                                  const QStyleOption *option, const QWidget *widget) const
{
    switch (element) {
    case QStyle::SE_CheckBoxIndicator:
        return indicatorRectFor(option, isSwitch(widget) ? Kind::Switch : Kind::Check);
    case QStyle::SE_RadioButtonIndicator:
        return indicatorRectFor(option, Kind::Radio);
    case QStyle::SE_CheckBoxContents:
    case QStyle::SE_RadioButtonContents: {
        const Kind kind = element == QStyle::SE_RadioButtonContents ? Kind::Radio
                                                                    : (isSwitch(widget) ? Kind::Switch : Kind::Check);
        QRect r = option->rect;
        r.setLeft(r.left() + indicatorSize(kind).width() + kLabelSpacing);
        return QStyle::visualRect(option->direction, option->rect, r);
    }
    default:
        return std::nullopt;
    }
}

const Family &checksFamily()
{
    static const ChecksFamily family;
    return family;
}

} // namespace hx
