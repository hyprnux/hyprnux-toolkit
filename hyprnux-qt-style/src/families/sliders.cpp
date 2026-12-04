#include "sliders.h"

#include "paint.h"
#include "style.h"

#include <QPainter>
#include <QPainterPath>
#include <QProgressBar>
#include <QStyleOptionProgressBar>
#include <QStyleOptionSlider>
#include <QVariantAnimation>

#include <algorithm>

namespace hx {

namespace {

constexpr int kRing = metrics::focusRingOffset + metrics::focusRingWidth;
// The widget is as thick as the knob plus the room the focus ring needs.
constexpr int kThickness = metrics::sliderKnob + 2 * kRing;
constexpr int kTickLength = 6;
constexpr int kTickMargin = 2;
constexpr int kTickSpace = kTickLength + kTickMargin;
// QSlider::sizeHint reserves this much per tick side before asking the style.
constexpr int kQtTickSpace = 5;

struct Geometry {
    QRect groove; // the span the knob travels over, rail-thick
    QRect handle;
    bool horizontal = true;
};

Geometry geometry(const QStyleOptionSlider *o)
{
    Geometry g;
    g.horizontal = o->orientation == Qt::Horizontal;
    QRect r = o->rect;
    if (g.horizontal) {
        if (o->tickPosition & QSlider::TicksAbove)
            r.setTop(r.top() + kTickSpace);
        if (o->tickPosition & QSlider::TicksBelow)
            r.setBottom(r.bottom() - kTickSpace);
    } else {
        if (o->tickPosition & QSlider::TicksAbove)
            r.setLeft(r.left() + kTickSpace);
        if (o->tickPosition & QSlider::TicksBelow)
            r.setRight(r.right() - kTickSpace);
    }

    const int knob = metrics::sliderKnob;
    const int rail = metrics::sliderTrack;
    if (g.horizontal)
        g.groove = QRect(r.left() + kRing, r.top() + (r.height() - rail) / 2, std::max(0, r.width() - 2 * kRing), rail);
    else
        g.groove = QRect(r.left() + (r.width() - rail) / 2, r.top() + kRing, rail, std::max(0, r.height() - 2 * kRing));

    // Qt already folds RTL and the vertical default into `upsideDown`.
    const int span = (g.horizontal ? g.groove.width() : g.groove.height()) - knob;
    const int pos = QStyle::sliderPositionFromValue(o->minimum, o->maximum, o->sliderPosition, std::max(0, span),
                                                    o->upsideDown);
    if (g.horizontal)
        g.handle = QRect(g.groove.left() + pos, r.top() + (r.height() - knob) / 2, knob, knob);
    else
        g.handle = QRect(r.left() + (r.width() - knob) / 2, g.groove.top() + pos, knob, knob);
    return g;
}

void drawTicks(QPainter *p, const QStyleOptionSlider *o, const Geometry &g, const QColor &color)
{
    if (o->tickPosition == QSlider::NoTicks || o->maximum <= o->minimum)
        return;
    int interval = o->tickInterval;
    if (interval < 1)
        interval = o->pageStep;
    if (interval < 1)
        return;
    const int knob = metrics::sliderKnob;
    const int span = (g.horizontal ? g.groove.width() : g.groove.height()) - knob;
    // Ticks closer than 3px would only draw a smear.
    if (span <= 0 || double(span) * interval / (o->maximum - o->minimum) < 3.0)
        return;

    p->save();
    p->setPen(Qt::NoPen);
    p->setBrush(color);
    for (int v = o->minimum; v <= o->maximum; v += interval) {
        const int c = QStyle::sliderPositionFromValue(o->minimum, o->maximum, v, span, o->upsideDown) + knob / 2;
        if (g.horizontal) {
            const int x = g.groove.left() + c;
            if (o->tickPosition & QSlider::TicksAbove)
                p->drawRect(QRect(x, o->rect.top(), 1, kTickLength));
            if (o->tickPosition & QSlider::TicksBelow)
                p->drawRect(QRect(x, o->rect.bottom() - kTickLength + 1, 1, kTickLength));
        } else {
            const int y = g.groove.top() + c;
            if (o->tickPosition & QSlider::TicksAbove)
                p->drawRect(QRect(o->rect.left(), y, kTickLength, 1));
            if (o->tickPosition & QSlider::TicksBelow)
                p->drawRect(QRect(o->rect.right() - kTickLength + 1, y, kTickLength, 1));
        }
    }
    p->restore();
}

void pill(QPainter *p, const QRect &r, const QColor &color)
{
    paint::fillRoundedRect(p, r, std::min(r.width(), r.height()) / 2.0, color);
}

bool isBusy(const QStyleOptionProgressBar *o)
{
    return o->minimum == 0 && o->maximum == 0;
}

// The busy indicator's clock. Lives as a child of the progress bar, runs only
// while the bar is painted busy and visible (it stops itself otherwise, and the
// next paint restarts it).
qreal busyPhase(const QWidget *widget)
{
    constexpr auto kName = "_hx_busy";
    auto *anim = widget->findChild<QVariantAnimation *>(kName, Qt::FindDirectChildrenOnly);
    if (!anim) {
        auto *target = const_cast<QWidget *>(widget);
        anim = new QVariantAnimation(target);
        anim->setObjectName(kName);
        anim->setStartValue(0.0);
        anim->setEndValue(1.0);
        anim->setDuration(1400);
        anim->setLoopCount(-1);
        QObject::connect(anim, &QVariantAnimation::valueChanged, target, [anim, target]() {
            const auto *bar = qobject_cast<QProgressBar *>(target);
            if (!bar || !bar->isVisible() || bar->minimum() != 0 || bar->maximum() != 0) {
                anim->stop();
                return;
            }
            target->update();
        });
    }
    if (anim->state() != QAbstractAnimation::Running)
        anim->start();
    return anim->currentValue().toReal();
}

bool progressHorizontal(const QStyleOptionProgressBar *o)
{
#if QT_VERSION >= QT_VERSION_CHECK(6, 0, 0)
    return o->state & QStyle::State_Horizontal;
#else
    // Qt 5's option carries the orientation in a field of its own (Qt 6 moved
    // it to State_Horizontal), and code written for Qt 5 may fill only that.
    return o->orientation == Qt::Horizontal;
#endif
}

// Rail and progress groove share one look.
QColor railColor(const ModeColors &c, bool enabled)
{
    return enabled ? c.hover : paint::scaleAlpha(c.hover, 0.6);
}

void drawProgressGroove(const QStyleOptionProgressBar *o, QPainter *p)
{
    pill(p, o->rect, railColor(HyprnuxStyle::colors(), o->state & QStyle::State_Enabled));
}

void drawProgressContents(const QStyleOptionProgressBar *o, QPainter *p, const QWidget *widget)
{
    const ModeColors &c = HyprnuxStyle::colors();
    const bool enabled = o->state & QStyle::State_Enabled;
    const QColor accent = enabled ? c.accent : paint::scaleAlpha(c.accent, 0.35);
    QRect rect = o->rect;
    if (rect.isEmpty())
        return;

    const bool horizontal = progressHorizontal(o);
    const int thickness = metrics::progressHeight;
    bool reverse = horizontal && o->direction == Qt::RightToLeft;
    if (o->invertedAppearance)
        reverse = !reverse;

    if (isBusy(o)) {
        const qreal t = busyPhase(widget);
        const int length = horizontal ? rect.width() : rect.height();
        const int seg = std::max(thickness * 2, int(length * 0.35));
        const int offset = int(t * (length + seg)) - seg;
        QRect bar;
        if (horizontal)
            bar = QRect(reverse ? rect.right() + 1 - offset - seg : rect.left() + offset, rect.top(), seg, rect.height());
        else
            bar = QRect(rect.left(), reverse ? rect.bottom() + 1 - offset - seg : rect.top() + offset, rect.width(), seg);
        p->save();
        QPainterPath clip;
        const qreal r = std::min(rect.width(), rect.height()) / 2.0;
        clip.addRoundedRect(QRectF(rect), r, r);
        p->setClipPath(clip, Qt::IntersectClip);
        pill(p, bar, accent);
        p->restore();
        return;
    }

    // A fill shorter than the bar is thick would degrade to an ellipse: draw the
    // full pill and clip it to the fill instead.
    p->save();
    if (horizontal) {
        if (rect.width() < thickness) {
            p->setClipRect(rect, Qt::IntersectClip);
            if (reverse)
                rect.setLeft(rect.left() - thickness + rect.width());
            else
                rect.setWidth(thickness);
        }
    } else if (rect.height() < thickness) {
        p->setClipRect(rect, Qt::IntersectClip);
        if (reverse)
            rect.setHeight(thickness);
        else
            rect.setTop(rect.top() - thickness + rect.height());
    }
    pill(p, rect, accent);
    p->restore();
}

void drawProgressLabel(const QStyle &style, const QStyleOptionProgressBar *o, QPainter *p)
{
    if (!progressHorizontal(o) || isBusy(o))
        return;
    const Qt::Alignment h = o->textAlignment == Qt::AlignLeft ? Qt::AlignHCenter : o->textAlignment;
    style.drawItemText(p, o->rect, Qt::AlignVCenter | h, o->palette, o->state & QStyle::State_Enabled, o->text,
                       QPalette::Text);
}

} // namespace

bool SlidersFamily::drawComplexControl(const HyprnuxStyle &, QStyle::ComplexControl control,
                                       const QStyleOptionComplex *option, QPainter *painter, const QWidget *) const
{
    if (control != QStyle::CC_Slider)
        return false;
    const auto *o = qstyleoption_cast<const QStyleOptionSlider *>(option);
    if (!o)
        return false;

    const ModeColors &c = HyprnuxStyle::colors();
    const QStyle::State state = o->state;
    const bool enabled = state & QStyle::State_Enabled;
    const Geometry g = geometry(o);

    if (o->subControls & QStyle::SC_SliderTickmarks)
        drawTicks(painter, o, g, enabled ? c.borderEmphasis : paint::disabled(c.borderEmphasis));

    if (o->subControls & QStyle::SC_SliderGroove) {
        pill(painter, g.groove, railColor(c, enabled));
        // Fill from the minimum end to the knob center.
        const int knobCenter = g.horizontal ? g.handle.center().x() + 1 : g.handle.center().y() + 1;
        QRect fill = g.groove;
        if (g.horizontal) {
            if (o->upsideDown)
                fill.setLeft(knobCenter);
            else
                fill.setRight(knobCenter - 1);
        } else {
            if (o->upsideDown)
                fill.setTop(knobCenter);
            else
                fill.setBottom(knobCenter - 1);
        }
        if (fill.isValid() && !fill.isEmpty()) {
            painter->save();
            painter->setClipRect(fill);
            pill(painter, g.groove, enabled ? c.accent : paint::scaleAlpha(c.accent, 0.35));
            painter->restore();
        }
    }

    if (o->subControls & QStyle::SC_SliderHandle) {
        const bool active = o->activeSubControls & QStyle::SC_SliderHandle;
        const bool dragging = active && (state & (QStyle::State_On | QStyle::State_Sunken));
        const bool hover = enabled && active && (state & QStyle::State_MouseOver);
        // Hover grows the knob x1.15, dragging x1.25, around the same center; the
        // widget's thickness already has the room.
        const qreal scale = dragging ? 1.25 : (hover ? 1.15 : 1.0);
        const qreal d = metrics::sliderKnob * scale;
        const QPointF center = QRectF(g.handle).center();
        const QRectF knob(center.x() - d / 2, center.y() - d / 2, d, d);
        const qreal radius = d / 2;

        const QColor white = enabled ? QColor(Qt::white) : paint::scaleAlpha(QColor(Qt::white), 0.6);
        const QColor edge = dragging ? c.borderFocus : c.borderSubtle;
        paint::fillAndStroke(painter, knob, radius, white, edge);

        if (enabled && (state & QStyle::State_HasFocus) && (state & QStyle::State_KeyboardFocusChange)) {
            // hyprnux-ui rings the whole slider as a pill, not the knob.
            const QRectF ring = g.horizontal
                ? QRectF(g.groove.left(), g.handle.top(), g.groove.width(), metrics::sliderKnob)
                : QRectF(g.handle.left(), g.groove.top(), metrics::sliderKnob, g.groove.height());
            paint::focusRing(painter, ring, std::min(ring.width(), ring.height()) / 2, c.borderFocus);
        }
    }
    return true;
}

bool SlidersFamily::drawControl(const HyprnuxStyle &style, QStyle::ControlElement element, const QStyleOption *option,
                                QPainter *painter, const QWidget *widget) const
{
    const auto *o = qstyleoption_cast<const QStyleOptionProgressBar *>(option);
    if (!o)
        return false;
    // Busy bars without a QProgressBar (QML) are animated by Breeze's own engine.
    const bool ownsBusy = qobject_cast<const QProgressBar *>(widget) != nullptr;
    switch (element) {
    case QStyle::CE_ProgressBar: {
        if (isBusy(o) && !ownsBusy)
            return false;
        // Breeze's composite would call its own groove/contents drawing, so the
        // three parts are composed here.
        QStyleOptionProgressBar part = *o;
        part.rect = style.subElementRect(QStyle::SE_ProgressBarGroove, o, widget);
        drawProgressGroove(&part, painter);
        part.rect = style.subElementRect(QStyle::SE_ProgressBarContents, o, widget);
        drawProgressContents(&part, painter, widget);
        if (o->textVisible && !isBusy(o)) {
            part.rect = style.subElementRect(QStyle::SE_ProgressBarLabel, o, widget);
            drawProgressLabel(style, &part, painter);
        }
        return true;
    }
    case QStyle::CE_ProgressBarGroove:
        drawProgressGroove(o, painter);
        return true;
    case QStyle::CE_ProgressBarContents:
        if (isBusy(o) && !ownsBusy)
            return false;
        drawProgressContents(o, painter, widget);
        return true;
    case QStyle::CE_ProgressBarLabel:
        drawProgressLabel(style, o, painter);
        return true;
    default:
        return false;
    }
}

std::optional<int> SlidersFamily::pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric metric,
                                              const QStyleOption *option, const QWidget *) const
{
    switch (metric) {
    case QStyle::PM_SliderThickness:
    case QStyle::PM_SliderControlThickness:
        return kThickness;
    case QStyle::PM_SliderLength:
        return metrics::sliderKnob;
    case QStyle::PM_SliderTickmarkOffset:
        return kTickSpace;
    case QStyle::PM_SliderSpaceAvailable:
        if (const auto *o = qstyleoption_cast<const QStyleOptionSlider *>(option)) {
            const Geometry g = geometry(o);
            return std::max(0, (g.horizontal ? g.groove.width() : g.groove.height()) - metrics::sliderKnob);
        }
        return std::nullopt;
    default:
        return std::nullopt;
    }
}

std::optional<QSize> SlidersFamily::sizeFromContents(const HyprnuxStyle &, QStyle::ContentsType type,
                                                     const QStyleOption *option, const QSize &contents,
                                                     const QWidget *) const
{
    if (type != QStyle::CT_Slider)
        return std::nullopt;
    const auto *o = qstyleoption_cast<const QStyleOptionSlider *>(option);
    if (!o)
        return contents;
    QSize size = contents;
    const int extra = kTickSpace - kQtTickSpace;
    const int sides = ((o->tickPosition & QSlider::TicksAbove) ? 1 : 0) + ((o->tickPosition & QSlider::TicksBelow) ? 1 : 0);
    if (o->orientation == Qt::Horizontal)
        size.rheight() += extra * sides;
    else
        size.rwidth() += extra * sides;
    return size;
}

std::optional<QRect> SlidersFamily::subControlRect(const HyprnuxStyle &, QStyle::ComplexControl control,
                                                   const QStyleOptionComplex *option, QStyle::SubControl sub,
                                                   const QWidget *) const
{
    if (control != QStyle::CC_Slider)
        return std::nullopt;
    const auto *o = qstyleoption_cast<const QStyleOptionSlider *>(option);
    if (!o)
        return std::nullopt;
    const Geometry g = geometry(o);
    switch (sub) {
    case QStyle::SC_SliderGroove:
        return g.groove;
    case QStyle::SC_SliderHandle:
        return g.handle;
    case QStyle::SC_SliderTickmarks:
        return o->rect;
    default:
        return std::nullopt;
    }
}

const Family &slidersFamily()
{
    static const SlidersFamily family;
    return family;
}

} // namespace hx
