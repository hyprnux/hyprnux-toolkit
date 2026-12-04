#include "focus.h"

#include "buttons.h"
#include "checks.h"
#include "inputs.h"
#include "paint.h"
#include "style.h"

#include <QAbstractButton>
#include <QAbstractSpinBox>
#include <QCheckBox>
#include <QComboBox>
#include <QCoreApplication>
#include <QDial>
#include <QEvent>
#include <QFocusFrame>
#include <QGroupBox>
#include <QPushButton>
#include <QLineEdit>
#include <QPainter>
#include <QRadioButton>
#include <QSlider>
#include <QStyleOptionButton>
#include <QStyleOptionFocusRect>

#include <algorithm>

namespace hx {

namespace {

// Room the ring needs around the control: offset + stroke.
constexpr int kMargin = metrics::focusRingOffset + metrics::focusRingWidth;

// Entries never get an outside ring: focus is a 2px border_focus edge painted
// inside the frame (inputs.cpp). A spin box or editable combo paints that edge
// for the line edit it hosts, so the owner repaints on the edit's focus changes.
class InputFrame final : public QObject {
public:
    static InputFrame &instance()
    {
        static InputFrame *self = new InputFrame(QCoreApplication::instance());
        return *self;
    }

protected:
    bool eventFilter(QObject *watched, QEvent *event) override
    {
        auto *edit = qobject_cast<QLineEdit *>(watched);
        if (!edit)
            return false;
        switch (event->type()) {
        case QEvent::FocusIn:
        case QEvent::FocusOut:
        case QEvent::Hide:
            if (QWidget *owner = inputOwnerOf(edit))
                owner->update();
            break;
        default:
            break;
        }
        return false;
    }

private:
    explicit InputFrame(QObject *parent)
        : QObject(parent)
    {
    }
};

// Widgets whose ring is a frame; PE_FrameFocusRect must not draw a second one.
bool hasFrameRing(const QWidget *w)
{
    return qobject_cast<const QAbstractButton *>(w) || qobject_cast<const QAbstractSpinBox *>(w)
        || qobject_cast<const QComboBox *>(w) || qobject_cast<const QLineEdit *>(w)
        || qobject_cast<const QSlider *>(w) || qobject_cast<const QDial *>(w) || qobject_cast<const QGroupBox *>(w)
        || (w && w->inherits("QTextEdit")) || (w && w->inherits("QPlainTextEdit"));
}

struct Ring {
    QRectF control; // in frame coordinates
    qreal radius = 0;
    bool draw = true;
};

Ring ringFor(const HyprnuxStyle &style, const QWidget *target, const QPoint &origin)
{
    const QRect rect(origin, target->size());
    const qreal medium = style.radius(Radius::Medium);

    if (qobject_cast<const QGroupBox *>(target))
        return {rect, 0, false};
    if (qobject_cast<const QLineEdit *>(target) || qobject_cast<const QAbstractSpinBox *>(target)
        || qobject_cast<const QComboBox *>(target))
        return {rect, 0, false}; // inside edge, see the comment on InputFrame
    if (const auto *check = qobject_cast<const QCheckBox *>(target)) {
        if (isSwitch(check)) {
            QStyleOptionButton opt;
            opt.initFrom(check);
            opt.rect = check->rect();
            const QRect ind = style.subElementRect(QStyle::SE_CheckBoxIndicator, &opt, check).translated(origin);
            return {ind, ind.height() / 2.0, true};
        }
        // hyprnux-ui rings the whole row, label included.
        return {rect, qreal(style.radius(Radius::Small)), true};
    }
    if (qobject_cast<const QRadioButton *>(target))
        return {rect, medium, true};
    // The slider family draws its own pill ring around the whole widget.
    if (qobject_cast<const QSlider *>(target))
        return {rect, 0, false};
    if (qobject_cast<const QDial *>(target))
        return {rect, std::min(rect.width(), rect.height()) / 2.0, true};
    // A push button's ring follows its panel: a raised one's pill, above its shadow.
    if (const auto *push = qobject_cast<const QPushButton *>(target)) {
        QStyleOptionButton opt;
        opt.initFrom(push);
        if (push->isFlat())
            opt.features |= QStyleOptionButton::Flat;
        if (push->isChecked())
            opt.state |= QStyle::State_On;
        qreal radius = medium;
        const QRectF panel = pushButtonPanel(style, &opt, push, QRectF(rect), &radius);
        return {panel, radius, true};
    }
    if (qobject_cast<const QAbstractButton *>(target) || target->inherits("QTextEdit")
        || target->inherits("QPlainTextEdit"))
        return {rect, medium, true};
    return {rect, qreal(style.radius(Radius::Small)), true};
}

} // namespace

bool FocusFamily::drawPrimitive(const HyprnuxStyle &style, QStyle::PrimitiveElement element,
                                const QStyleOption *option, QPainter *painter, const QWidget *widget) const
{
    if (element != QStyle::PE_FrameFocusRect)
        return false;
    if (hasFrameRing(widget))
        return true;
    // Item-like elements: only while the window is navigated by keyboard.
    const bool keyboard = (option->state & QStyle::State_KeyboardFocusChange)
        && (!widget || widget->window()->testAttribute(Qt::WA_KeyboardFocusChange));
    if (keyboard)
        paint::strokeRoundedRect(painter, option->rect, style.radius(Radius::Small), style.colors().borderFocus,
                                 metrics::focusRingWidth);
    return true;
}

bool FocusFamily::drawControl(const HyprnuxStyle &style, QStyle::ControlElement element, const QStyleOption *option,
                              QPainter *painter, const QWidget *widget) const
{
    if (element != QStyle::CE_FocusFrame)
        return false;
    const auto *frame = qobject_cast<const QFocusFrame *>(widget);
    const QWidget *target = frame ? frame->widget() : nullptr;
    if (!target)
        return true;

    const Ring ring = ringFor(style, target, QPoint(kMargin, kMargin));
    if (ring.draw && option)
        paint::focusRing(painter, ring.control, ring.radius, style.colors().borderFocus);
    return true;
}

std::optional<int> FocusFamily::pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric metric,
                                            const QStyleOption *option, const QWidget *widget) const
{
    if (metric != QStyle::PM_FocusFrameHMargin && metric != QStyle::PM_FocusFrameVMargin)
        return std::nullopt;
    // QFocusFrame asks without option or widget; the item views ask with both
    // (text margin) and keep the base answer.
    if (qobject_cast<const QFocusFrame *>(widget) || (!widget && !option))
        return kMargin;
    return std::nullopt;
}

void FocusFamily::polish(const HyprnuxStyle &, QWidget *widget) const
{
    if (qobject_cast<QLineEdit *>(widget))
        widget->installEventFilter(&InputFrame::instance());
}

void FocusFamily::unpolish(const HyprnuxStyle &, QWidget *widget) const
{
    if (qobject_cast<QLineEdit *>(widget))
        widget->removeEventFilter(&InputFrame::instance());
}

const Family &focusFamily()
{
    static const FocusFamily family;
    return family;
}

} // namespace hx
