#include "buttons.h"

#include "paint.h"
#include "style.h"

#include <QAbstractButton>
#include <QPushButton>
#include <cmath>
#include <QDialogButtonBox>
#include <QFontMetrics>
#include <QGuiApplication>
#include <QPainter>
#include <QPainterPath>
#include <QStyleOptionButton>
#include <QTabBar>
#include <QToolButton>

namespace hx {

namespace {

enum class Role { Normal, Suggested, Destructive };

constexpr int kPadX = 14;        // horizontal padding inside a push button
constexpr int kPadY = 8;         // vertical padding around the content
constexpr int kPadYSmall = 2;    // the same for `hyprnux-size`=small: its height is the text's, at least 28
constexpr int kMinTextWidth = 72;
constexpr int kItemSpacing = 6;
constexpr int kMenuIndicator = 20;
constexpr int kToolButtonHeight = 32; // auto-raise (toolbar) tool buttons

bool isSmall(const QWidget *w)
{
    return w && w->property("hyprnux-size").toString() == QLatin1String("small");
}

Role roleOf(const QStyleOption *option, const QWidget *widget)
{
    if (widget) {
        const QString role = widget->property("hyprnux-role").toString();
        if (role == QLatin1String("destructive"))
            return Role::Destructive;
        if (role == QLatin1String("suggested"))
            return Role::Suggested;
        if (const auto *button = qobject_cast<const QAbstractButton *>(widget)) {
            if (const auto *box = qobject_cast<const QDialogButtonBox *>(button->parentWidget());
                box && box->buttonRole(const_cast<QAbstractButton *>(button)) == QDialogButtonBox::DestructiveRole)
                return Role::Destructive;
        }
    }
    if (const auto *b = qstyleoption_cast<const QStyleOptionButton *>(option);
        b && (b->features & QStyleOptionButton::DefaultButton))
        return Role::Suggested;
    return Role::Normal;
}

bool isFlat(const QStyleOption *option)
{
    if (option->state & QStyle::State_AutoRaise)
        return true;
    const auto *b = qstyleoption_cast<const QStyleOptionButton *>(option);
    return b && (b->features & QStyleOptionButton::Flat);
}

// Push buttons whose layout follows secondaryButton "raised" (see pushButtonPanel()).
bool raisedLayout(const HyprnuxStyle &style, const QStyleOption *option, const QWidget *widget)
{
    return style.secondaryRaised() && qobject_cast<const QPushButton *>(widget) && !isFlat(option);
}

// hyprnux-ui's raised secondary button: its drop shadow (a soft black blur below, drawn as
// stacked spreads, outside the pill only, like a CSS box-shadow: the translucent fill must
// not darken), then the pill of its state's fill and its 1px edge.
void drawRaised(const HyprnuxStyle &style, const QStyleOption *option, QPainter *painter, const QRectF &pill)
{
    const RaisedButton &raised = style.raised();
    const bool enabled = option->state & QStyle::State_Enabled;
    const bool hovered = enabled && (option->state & QStyle::State_MouseOver);
    const bool down = enabled && (option->state & QStyle::State_Sunken);
    const qreal radius = pill.height() / 2;
    if (enabled) {
        painter->save();
        QPainterPath outside;
        outside.addRect(painter->clipBoundingRect().isEmpty() ? QRectF(option->rect) : painter->clipBoundingRect());
        QPainterPath inside;
        inside.addRoundedRect(pill, radius, radius);
        painter->setClipPath(outside.subtracted(inside), Qt::IntersectClip);
        const QColor shadow = down ? raised.shadowPressed : raised.shadow;
        const qreal offset = down ? raised.shadowOffsetYPressed : raised.shadowOffsetY;
        constexpr int kLayers = 4;
        const QColor layer = paint::scaleAlpha(shadow, 1.0 / kLayers);
        for (int i = 1; i <= kLayers; ++i) {
            const qreal spread = raised.shadowBlur / 2 * i / kLayers;
            const QRectF r = pill.translated(0, offset).adjusted(-spread, -spread, spread, spread);
            paint::fillRoundedRect(painter, r, radius + spread, layer);
        }
        painter->restore();
    }
    const QColor fill = !enabled ? raised.fillDisabled
        : down                  ? raised.fillPressed
        : hovered               ? raised.fillHover
                                : raised.fill;
    paint::fillRoundedRect(painter, pill, radius, fill);
    paint::strokeRoundedRect(painter, pill, radius, raised.edge);
}

void drawPanel(const HyprnuxStyle &style, const QStyleOption *option, QPainter *painter, const QWidget *widget)
{
    const ModeColors &c = style.colors();
    const bool enabled = option->state & QStyle::State_Enabled;
    const bool hovered = enabled && (option->state & QStyle::State_MouseOver);
    const bool down = enabled && (option->state & QStyle::State_Sunken);
    const bool checked = option->state & QStyle::State_On;
    const bool flat = isFlat(option);
    const Role role = roleOf(option, widget);

    // hyprnux-ui button_style: hover moves the fill toward white (dark) or black
    // (light), pressed toward black.
    const QColor lift = style.isDark() ? QColor(Qt::white) : QColor(Qt::black);
    const QColor black(Qt::black);
    const qreal medium = style.radius(Radius::Medium);
    const QRectF r = raisedLayout(style, option, widget)
        ? QRectF(option->rect).adjusted(0, 0, 0, -raisedShadowMargin(style))
        : QRectF(option->rect);
    const qreal radius = medium;

    QColor fill = Qt::transparent;
    QColor stroke = Qt::transparent;
    if (role != Role::Normal) {
        fill = role == Role::Suggested ? c.accentStrong : c.danger;
        if (down)
            fill = paint::mixToward(fill, black, 0.16);
        else if (hovered)
            fill = paint::mixToward(fill, lift, 0.12);
        if (!enabled)
            fill = paint::scaleAlpha(fill, 0.35);
        paint::fillRoundedRect(painter, r, radius, fill);
        return;
    }
    if (checked) {
        // No hyprnux-ui equivalent (its toggled buttons are solid accent chips).
        fill = c.accentContainer;
        stroke = paint::withAlpha(c.accent, 0x99);
        if (!enabled) {
            fill = paint::disabled(fill);
            stroke = paint::disabled(stroke);
        }
        paint::fillRoundedRect(painter, r, radius, fill);
        if (down)
            paint::overlay(painter, r, radius, c.pressed);
        else if (hovered)
            paint::overlay(painter, r, radius, c.hover);
        paint::strokeRoundedRect(painter, r, radius, stroke);
        return;
    }
    if (flat) {
        if (down)
            paint::overlay(painter, r, radius, c.pressed);
        else if (hovered)
            paint::overlay(painter, r, radius, c.hover);
        return;
    }
    if (raisedLayout(style, option, widget)) {
        drawRaised(style, option, painter, r);
        return;
    }
    fill = c.surfaceRegular;
    stroke = c.borderSubtle;
    if (down) {
        fill = paint::mixToward(fill, black, 0.08);
        stroke = c.borderEmphasis;
    } else if (hovered) {
        fill = paint::mixToward(fill, lift, 0.06);
        stroke = c.borderEmphasis;
    }
    if (!enabled)
        fill = paint::scaleAlpha(fill, 0.6);
    paint::fillRoundedRect(painter, r, radius, fill);
    paint::strokeRoundedRect(painter, r, radius, stroke);
}

// hyprnux-ui labels are Medium (500).
void drawLabel(const HyprnuxStyle &style, const QStyleOptionButton &option, QPainter *painter, const QWidget *widget)
{
    painter->save();
    QFont font = painter->font();
    font.setWeight(QFont::Medium);
    painter->setFont(font);
    style.baseStyle()->drawControl(QStyle::CE_PushButtonLabel, &option, painter, widget);
    painter->restore();
}

int minHeight(const QStyleOption *option, const QWidget *widget)
{
    if (isSmall(widget))
        return metrics::buttonHeightSmall;
    return (option->state & QStyle::State_AutoRaise) ? kToolButtonHeight : metrics::buttonHeight;
}

} // namespace

bool ButtonsFamily::drawPrimitive(const HyprnuxStyle &style, QStyle::PrimitiveElement element,
                                  const QStyleOption *option, QPainter *painter, const QWidget *widget) const
{
    switch (element) {
    case QStyle::PE_PanelButtonCommand:
        drawPanel(style, option, painter, widget);
        return true;
    case QStyle::PE_PanelButtonTool:
        // Tab bar scroll buttons belong to the tabs family.
        if (widget && qobject_cast<const QTabBar *>(widget->parentWidget()))
            return false;
        drawPanel(style, option, painter, widget);
        return true;
    default:
        return false;
    }
}

bool ButtonsFamily::drawControl(const HyprnuxStyle &style, QStyle::ControlElement element, const QStyleOption *option,
                                QPainter *painter, const QWidget *widget) const
{
    switch (element) {
    case QStyle::CE_PushButtonBevel:
        // Breeze draws its own bevel here without going through the primitive.
        drawPanel(style, option, painter, widget);
        return true;
    case QStyle::CE_PushButtonLabel: {
        const auto *button = qstyleoption_cast<const QStyleOptionButton *>(option);
        if (!button)
            return false;
        // The label is centered on the panel, above a raised button's shadow margin.
        QStyleOptionButton copy(*button);
        if (raisedLayout(style, option, widget))
            copy.rect.adjust(0, 0, 0, -raisedShadowMargin(style));
        if (roleOf(option, widget) == Role::Normal) {
            drawLabel(style, copy, painter, widget);
            return true;
        }
        // Text on an accent or danger fill is onAccent, not the palette's primary text.
        const ModeColors &c = style.colors();
        for (const QPalette::ColorGroup group : {QPalette::Active, QPalette::Inactive, QPalette::Normal}) {
            copy.palette.setColor(group, QPalette::ButtonText, c.onAccent);
            copy.palette.setColor(group, QPalette::WindowText, c.onAccent);
        }
        copy.palette.setColor(QPalette::Disabled, QPalette::ButtonText, paint::disabled(c.onAccent));
        copy.palette.setColor(QPalette::Disabled, QPalette::WindowText, paint::disabled(c.onAccent));
        drawLabel(style, copy, painter, widget);
        return true;
    }
    default:
        return false;
    }
}

bool ButtonsFamily::drawComplexControl(const HyprnuxStyle &style, QStyle::ComplexControl control,
                                       const QStyleOptionComplex *option, QPainter *painter,
                                       const QWidget *widget) const
{
    if (control != QStyle::CC_ToolButton)
        return false;
    const auto *tool = qstyleoption_cast<const QStyleOptionToolButton *>(option);
    if (!tool || (widget && qobject_cast<const QTabBar *>(widget->parentWidget())))
        return false;

    if (tool->subControls & QStyle::SC_ToolButton) {
        QStyleOptionToolButton panel(*tool);
        if (!(tool->state & QStyle::State_AutoRaise))
            panel.rect = style.subControlRect(QStyle::CC_ToolButton, tool, QStyle::SC_ToolButton, widget);
        drawPanel(style, &panel, painter, widget);
    }
    // Breeze paints its own panel from the state flags; an idle flat button
    // paints none, so it only draws the arrow and the label.
    QStyleOptionToolButton rest(*tool);
    rest.state |= QStyle::State_AutoRaise;
    rest.state &= ~(QStyle::State_MouseOver | QStyle::State_Sunken | QStyle::State_On | QStyle::State_HasFocus
                    | QStyle::State_KeyboardFocusChange);
    style.baseStyle()->drawComplexControl(control, &rest, painter, widget);
    return true;
}

std::optional<int> ButtonsFamily::pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric metric, const QStyleOption *,
                                              const QWidget *) const
{
    switch (metric) {
    case QStyle::PM_ToolBarIconSize:
        return 20;
    case QStyle::PM_ButtonIconSize:
        return metrics::iconSize;
    default:
        return std::nullopt;
    }
}

std::optional<QSize> ButtonsFamily::sizeFromContents(const HyprnuxStyle &style, QStyle::ContentsType type,
                                                     const QStyleOption *option, const QSize &contents,
                                                     const QWidget *widget) const
{
    if (type == QStyle::CT_PushButton) {
        const auto *button = qstyleoption_cast<const QStyleOptionButton *>(option);
        if (!button)
            return std::nullopt;
        const bool hasText = !button->text.isEmpty();
        const bool flat = button->features & QStyleOptionButton::Flat;
        const bool hasIcon = !button->icon.isNull()
            && (flat || !hasText || style.styleHint(QStyle::SH_DialogButtonBox_ButtonsHaveIcons, option, widget, nullptr));

        QSize size = contents;
        if (hasText || hasIcon) {
            size = QSize(0, 0);
            if (hasText) {
                QFont medium = widget ? widget->font() : QGuiApplication::font();
                medium.setWeight(QFont::Medium);
                size = QFontMetrics(medium).size(Qt::TextShowMnemonic, button->text);
            }
            if (hasIcon) {
                const QSize icon = button->iconSize.isValid() ? button->iconSize
                                                              : QSize(metrics::iconSize, metrics::iconSize);
                size.setHeight(qMax(size.height(), icon.height()));
                size.rwidth() += icon.width() + (hasText ? kItemSpacing : 0);
            }
        }
        if (button->features & QStyleOptionButton::HasMenu)
            size.rwidth() += kMenuIndicator + ((hasText || hasIcon) ? kItemSpacing : 0);

        size += QSize(2 * kPadX, 2 * (isSmall(widget) ? kPadYSmall : kPadY));
        if (hasText && !flat)
            size.setWidth(qMax(size.width(), kMinTextWidth));
        size.setHeight(qMax(size.height(), minHeight(option, widget)));
        if (!hasText)
            size.setWidth(qMax(size.width(), size.height())); // icon-only: at least square
        if (raisedLayout(style, option, widget))
            size.rheight() += raisedShadowMargin(style);
        return size;
    }
    if (type == QStyle::CT_ToolButton) {
        QSize size = style.baseStyle()->sizeFromContents(type, option, contents, widget);
        const int height = qMax(size.height(), minHeight(option, widget));
        const auto *tool = qstyleoption_cast<const QStyleOptionToolButton *>(option);
        const bool iconOnly = tool && tool->toolButtonStyle == Qt::ToolButtonIconOnly;
        size.setHeight(height);
        if (iconOnly)
            size.setWidth(qMax(size.width(), height));
        else
            size.rwidth() += 4;
        return size;
    }
    return std::nullopt;
}

int raisedShadowMargin(const HyprnuxStyle &style)
{
    const RaisedButton &raised = style.raised();
    return int(std::ceil(raised.shadowOffsetY + raised.shadowBlur / 2));
}

QRectF pushButtonPanel(const HyprnuxStyle &style, const QStyleOption *option, const QWidget *widget,
                       const QRectF &rect, qreal *radius)
{
    *radius = style.radius(Radius::Medium);
    if (!raisedLayout(style, option, widget))
        return rect;
    const QRectF panel = rect.adjusted(0, 0, 0, -raisedShadowMargin(style));
    if (roleOf(option, widget) == Role::Normal && !(option->state & QStyle::State_On))
        *radius = panel.height() / 2;
    return panel;
}

const Family &buttonsFamily()
{
    static const ButtonsFamily family;
    return family;
}

} // namespace hx
