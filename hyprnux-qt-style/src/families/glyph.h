// Small stroked glyphs shared by the buttons/checks/inputs families: chevron,
// plus, minus, check mark, dash. Straight strokes are snapped to the device
// pixel grid so a 1.5px line stays crisp at any scale factor.
#pragma once

#include "paint.h"

#include <QPainter>
#include <QPainterPath>
#include <QPen>

#include <algorithm>
#include <cmath>

namespace hx::glyph {

// Stroke width in whole device pixels, at least one (logical `width`).
inline int deviceWidth(const QPainter *p, qreal width)
{
    return std::max(1, int(std::lround(width * paint::deviceRatio(p))));
}

// Center coordinate (logical px) that puts a stroke `devWidth` device pixels
// wide exactly on the pixel grid around `v`.
inline qreal crisp(qreal v, int devWidth, qreal dpr)
{
    const qreal dev = v * dpr;
    const qreal snapped = (devWidth % 2) ? std::floor(dev) + 0.5 : std::round(dev);
    return snapped / dpr;
}

inline void beginStroke(QPainter *p, const QColor &color, qreal widthLogical)
{
    p->save();
    p->setRenderHint(QPainter::Antialiasing, true);
    p->setBrush(Qt::NoBrush);
    QPen pen(color, widthLogical);
    pen.setCapStyle(Qt::RoundCap);
    pen.setJoinStyle(Qt::RoundJoin);
    p->setPen(pen);
}

// Horizontal / vertical bar of `length` logical px centered on `center`.
inline void bar(QPainter *p, const QPointF &center, qreal length, bool horizontal, const QColor &color,
                qreal width = 1.5)
{
    const qreal dpr = paint::deviceRatio(p);
    const int dev = deviceWidth(p, width);
    const qreal w = dev / dpr;
    const qreal cx = horizontal ? std::round(center.x() * dpr) / dpr : crisp(center.x(), dev, dpr);
    const qreal cy = horizontal ? crisp(center.y(), dev, dpr) : std::round(center.y() * dpr) / dpr;
    beginStroke(p, color, w);
    if (horizontal)
        p->drawLine(QPointF(cx - length / 2, cy), QPointF(cx + length / 2, cy));
    else
        p->drawLine(QPointF(cx, cy - length / 2), QPointF(cx, cy + length / 2));
    p->restore();
}

inline void minus(QPainter *p, const QPointF &center, qreal size, const QColor &color)
{
    bar(p, center, size, true, color);
}

inline void plus(QPainter *p, const QPointF &center, qreal size, const QColor &color)
{
    bar(p, center, size, true, color);
    bar(p, center, size, false, color);
}

// Down-pointing chevron `width` wide.
inline void chevronDown(QPainter *p, const QPointF &center, qreal width, const QColor &color)
{
    const qreal h = width * 0.5;
    beginStroke(p, color, 1.5);
    QPainterPath path;
    path.moveTo(center.x() - width / 2, center.y() - h / 2);
    path.lineTo(center.x(), center.y() + h / 2);
    path.lineTo(center.x() + width / 2, center.y() - h / 2);
    p->drawPath(path);
    p->restore();
}

// Up/down double chevron (hyprnux-ui CaretUpDown), `width` wide.
inline void chevronUpDown(QPainter *p, const QPointF &center, qreal width, const QColor &color)
{
    const qreal h = width * 0.4;
    const qreal gap = width * 0.2;
    beginStroke(p, color, 1.5);
    QPainterPath path;
    path.moveTo(center.x() - width / 2, center.y() - gap);
    path.lineTo(center.x(), center.y() - gap - h);
    path.lineTo(center.x() + width / 2, center.y() - gap);
    path.moveTo(center.x() - width / 2, center.y() + gap);
    path.lineTo(center.x(), center.y() + gap + h);
    path.lineTo(center.x() + width / 2, center.y() + gap);
    p->drawPath(path);
    p->restore();
}

// Check mark filling `box` (its proportions are those of an 18px check box).
inline void checkMark(QPainter *p, const QRectF &box, const QColor &color)
{
    beginStroke(p, color, 2.0);
    QPainterPath path;
    const auto at = [&](qreal fx, qreal fy) { return QPointF(box.left() + box.width() * fx, box.top() + box.height() * fy); };
    path.moveTo(at(0.28, 0.52));
    path.lineTo(at(0.43, 0.67));
    path.lineTo(at(0.73, 0.34));
    p->drawPath(path);
    p->restore();
}

} // namespace hx::glyph
