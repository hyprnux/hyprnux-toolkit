#include "paint.h"

#include <QPaintDevice>
#include <QPainter>

#include <algorithm>
#include <cmath>

namespace hx::paint {

QColor withAlpha(const QColor &c, int alpha)
{
    QColor out = c;
    out.setAlpha(std::clamp(alpha, 0, 255));
    return out;
}

QColor scaleAlpha(const QColor &c, qreal factor)
{
    return withAlpha(c, int(std::lround(c.alpha() * factor)));
}

QColor over(const QColor &top, const QColor &bottom)
{
    const qreal ta = top.alphaF();
    const qreal ba = bottom.alphaF();
    const qreal oa = ta + ba * (1.0 - ta);
    if (oa <= 0.0)
        return Qt::transparent;
    auto mix = [&](qreal t, qreal b) { return (t * ta + b * ba * (1.0 - ta)) / oa; };
    QColor out;
    out.setRgbF(float(mix(top.redF(), bottom.redF())), float(mix(top.greenF(), bottom.greenF())),
                float(mix(top.blueF(), bottom.blueF())), float(oa));
    return out;
}

QColor disabled(const QColor &c)
{
    return scaleAlpha(c, 0.5);
}

QColor mixToward(const QColor &c, const QColor &target, qreal t)
{
    QColor out;
    out.setRgbF(float(c.redF() + (target.redF() - c.redF()) * t), float(c.greenF() + (target.greenF() - c.greenF()) * t),
                float(c.blueF() + (target.blueF() - c.blueF()) * t), float(c.alphaF()));
    return out;
}

QColor blend(const QColor &a, const QColor &b, qreal t)
{
    QColor out;
    out.setRgbF(float(a.redF() + (b.redF() - a.redF()) * t), float(a.greenF() + (b.greenF() - a.greenF()) * t),
                float(a.blueF() + (b.blueF() - a.blueF()) * t), float(a.alphaF() + (b.alphaF() - a.alphaF()) * t));
    return out;
}

qreal deviceRatio(const QPainter *p)
{
    return p && p->device() ? std::max<qreal>(1.0, p->device()->devicePixelRatioF()) : 1.0;
}

QPixmap iconPixmap(const QIcon &icon, const QSize &size, qreal dpr, QIcon::Mode mode, QIcon::State state)
{
#if QT_VERSION >= QT_VERSION_CHECK(6, 0, 0)
    return icon.pixmap(size, dpr, mode, state);
#else
    Q_UNUSED(dpr);
    return icon.pixmap(size, mode, state);
#endif
}

static qreal snap(qreal v, qreal dpr)
{
    return std::round(v * dpr) / dpr;
}

QRectF alignToPixels(const QRectF &r, qreal dpr)
{
    return QRectF(QPointF(snap(r.left(), dpr), snap(r.top(), dpr)), QPointF(snap(r.right(), dpr), snap(r.bottom(), dpr)));
}

static qreal clampRadius(const QRectF &r, qreal radius)
{
    return std::clamp(radius, 0.0, std::min(r.width(), r.height()) / 2.0);
}

void fillRoundedRect(QPainter *p, const QRectF &r, qreal radius, const QColor &color)
{
    if (color.alpha() == 0 || r.isEmpty())
        return;
    const QRectF a = alignToPixels(r, deviceRatio(p));
    p->save();
    p->setRenderHint(QPainter::Antialiasing, true);
    p->setPen(Qt::NoPen);
    p->setBrush(color);
    const qreal rad = clampRadius(a, radius);
    p->drawRoundedRect(a, rad, rad);
    p->restore();
}

void strokeRoundedRect(QPainter *p, const QRectF &r, qreal radius, const QColor &color, qreal width)
{
    if (color.alpha() == 0 || r.isEmpty())
        return;
    const qreal dpr = deviceRatio(p);
    const qreal w = std::max<qreal>(1.0, std::round(width * dpr)) / dpr;
    const QRectF a = alignToPixels(r, dpr).adjusted(w / 2, w / 2, -w / 2, -w / 2);
    if (a.isEmpty())
        return;
    p->save();
    p->setRenderHint(QPainter::Antialiasing, true);
    p->setBrush(Qt::NoBrush);
    p->setPen(QPen(color, w));
    const qreal rad = clampRadius(a, radius - w / 2);
    p->drawRoundedRect(a, rad, rad);
    p->restore();
}

void fillAndStroke(QPainter *p, const QRectF &r, qreal radius, const QColor &fill, const QColor &stroke,
                   qreal strokeWidth)
{
    fillRoundedRect(p, r, radius, fill);
    strokeRoundedRect(p, r, radius, stroke, strokeWidth);
}

void overlay(QPainter *p, const QRectF &r, qreal radius, const QColor &color)
{
    fillRoundedRect(p, r, radius, color);
}

void focusRing(QPainter *p, const QRectF &control, qreal controlRadius, const QColor &color)
{
    const qreal grow = metrics::focusRingOffset + metrics::focusRingWidth;
    strokeRoundedRect(p, control.adjusted(-grow, -grow, grow, grow), controlRadius + grow, color,
                      metrics::focusRingWidth);
}

void softShadow(QPainter *p, const QRectF &r, qreal radius, int blur, qreal dy, int alpha)
{
    if (blur <= 0 || alpha <= 0)
        return;
    p->save();
    p->setRenderHint(QPainter::Antialiasing, true);
    p->setPen(Qt::NoPen);
    const int layerAlpha = std::max(1, alpha / blur);
    // Layers stack where they overlap, so the density falls off linearly
    // toward the outer edge.
    for (int i = blur; i >= 1; --i) {
        p->setBrush(QColor(0, 0, 0, layerAlpha));
        const QRectF layer = r.translated(0, dy).adjusted(-i, -i, i, i);
        p->drawRoundedRect(layer, radius + i, radius + i);
    }
    p->restore();
}

} // namespace hx::paint
