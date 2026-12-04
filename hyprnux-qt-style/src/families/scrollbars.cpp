#include "scrollbars.h"

#include "paint.h"
#include "style.h"

#include <QPainter>
#include <QStyleOptionSlider>

#include <algorithm>

namespace hx {

namespace {

constexpr int kLane = 10;       // PM_ScrollBarExtent
constexpr int kThumbWidth = 6;  // thumb thickness, fixed: it never widens
constexpr int kMinThumb = 24;

QRect grooveRect(const QStyleOptionSlider *o)
{
    return o->rect;
}

// Thumb along the groove, computed like every QStyle does. LTR first; a
// horizontal bar in RTL is mirrored at the end, `upsideDown` handled apart.
QRect sliderRect(const QStyleOptionSlider *o)
{
    const bool horizontal = o->state & QStyle::State_Horizontal;
    QRect groove = grooveRect(o);
    if (horizontal)
        groove = QStyle::visualRect(o->direction, o->rect, groove);

    if (o->minimum == o->maximum)
        return QRect();
    int space = horizontal ? groove.width() : groove.height();
    int length = int(space * qreal(o->pageStep) / (o->maximum - o->minimum + o->pageStep));
    length = std::min(std::max(length, kMinThumb), space);
    space -= length;
    if (space < 0)
        return QRect();

    int pos = space > 0 ? int(qRound(qreal(o->sliderPosition - o->minimum) / (o->maximum - o->minimum) * space)) : 0;
    if (o->upsideDown)
        pos = space - pos;

    QRect r = horizontal ? QRect(groove.left() + pos, groove.top(), length, groove.height())
                         : QRect(groove.left(), groove.top() + pos, groove.width(), length);
    return horizontal ? QStyle::visualRect(o->direction, o->rect, r) : r;
}

} // namespace

bool ScrollbarsFamily::drawComplexControl(const HyprnuxStyle &, QStyle::ComplexControl control,
                                          const QStyleOptionComplex *option, QPainter *painter, const QWidget *) const
{
    if (control != QStyle::CC_ScrollBar)
        return false;
    const auto *o = qstyleoption_cast<const QStyleOptionSlider *>(option);
    if (!o)
        return false;
    // The groove is transparent and there are no arrows: only the thumb is drawn.
    const QRect thumbArea = sliderRect(o);
    if (thumbArea.isEmpty())
        return true;

    const ModeColors &c = HyprnuxStyle::colors();
    const bool horizontal = o->state & QStyle::State_Horizontal;
    const bool enabled = o->state & QStyle::State_Enabled;
    const bool barHover = enabled && (o->state & QStyle::State_MouseOver);
    const bool onThumb = o->activeSubControls & QStyle::SC_ScrollBarSlider;
    const bool dragging = onThumb && (o->state & QStyle::State_Sunken);

    const int thickness = std::min(kThumbWidth,
                                   horizontal ? thumbArea.height() : thumbArea.width());
    QRect thumb;
    if (horizontal)
        thumb = QRect(thumbArea.left() + 1, thumbArea.top() + (thumbArea.height() - thickness) / 2,
                      thumbArea.width() - 2, thickness);
    else
        thumb = QRect(thumbArea.left() + (thumbArea.width() - thickness) / 2, thumbArea.top() + 1, thickness,
                      thumbArea.height() - 2);

    QColor color = (dragging || (barHover && onThumb)) ? c.borderEmphasis : c.borderSubtle;
    if (!enabled)
        color = paint::disabled(color);
    paint::fillRoundedRect(painter, thumb, thickness / 2.0, color);
    return true;
}

std::optional<int> ScrollbarsFamily::pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric metric,
                                                 const QStyleOption *, const QWidget *) const
{
    switch (metric) {
    case QStyle::PM_ScrollBarExtent:
        return kLane;
    case QStyle::PM_ScrollBarSliderMin:
        return kMinThumb;
    default:
        return std::nullopt;
    }
}

std::optional<QRect> ScrollbarsFamily::subControlRect(const HyprnuxStyle &, QStyle::ComplexControl control,
                                                      const QStyleOptionComplex *option, QStyle::SubControl sub,
                                                      const QWidget *) const
{
    if (control != QStyle::CC_ScrollBar)
        return std::nullopt;
    const auto *o = qstyleoption_cast<const QStyleOptionSlider *>(option);
    if (!o)
        return std::nullopt;
    const bool horizontal = o->state & QStyle::State_Horizontal;
    const QRect groove = grooveRect(o);
    switch (sub) {
    case QStyle::SC_ScrollBarGroove:
        return groove;
    case QStyle::SC_ScrollBarAddLine:
    case QStyle::SC_ScrollBarSubLine:
        return QRect();
    case QStyle::SC_ScrollBarSlider: {
        const QRect s = sliderRect(o);
        return s.isEmpty() ? groove : s;
    }
    case QStyle::SC_ScrollBarSubPage:
    case QStyle::SC_ScrollBarAddPage: {
        const QRect s = sliderRect(o);
        if (s.isEmpty())
            return QRect();
        // "Sub" is the part before the thumb in the reading direction (mirrored
        // for horizontal RTL), "add" the part after it.
        const bool before = sub == QStyle::SC_ScrollBarSubPage;
        if (horizontal) {
            const bool rtl = o->direction == Qt::RightToLeft;
            const bool left = before != rtl;
            return left ? QRect(groove.left(), groove.top(), s.left() - groove.left(), groove.height())
                        : QRect(s.right() + 1, groove.top(), groove.right() - s.right(), groove.height());
        }
        return before ? QRect(groove.left(), groove.top(), groove.width(), s.top() - groove.top())
                      : QRect(groove.left(), s.bottom() + 1, groove.width(), groove.bottom() - s.bottom());
    }
    default:
        return std::nullopt;
    }
}

std::optional<QStyle::SubControl> ScrollbarsFamily::hitTestComplexControl(const HyprnuxStyle &style,
                                                                          QStyle::ComplexControl control,
                                                                          const QStyleOptionComplex *option,
                                                                          const QPoint &pos, const QWidget *widget) const
{
    if (control != QStyle::CC_ScrollBar || !qstyleoption_cast<const QStyleOptionSlider *>(option))
        return std::nullopt;
    // Breeze hit-tests against its own rects (arrows included), so answer here.
    static const QStyle::SubControl order[] = {QStyle::SC_ScrollBarSlider, QStyle::SC_ScrollBarSubPage,
                                               QStyle::SC_ScrollBarAddPage};
    for (const QStyle::SubControl sc : order)
        if (style.subControlRect(control, option, sc, widget).contains(pos))
            return sc;
    return QStyle::SC_None;
}

std::optional<int> ScrollbarsFamily::styleHint(const HyprnuxStyle &, QStyle::StyleHint hint, const QStyleOption *,
                                               const QWidget *, QStyleHintReturn *) const
{
    if (hint == QStyle::SH_ScrollBar_Transient)
        return 0;
    return std::nullopt;
}

const Family &scrollbarsFamily()
{
    static const ScrollbarsFamily family;
    return family;
}

} // namespace hx
