// Shared drawing helpers and metrics for the control families.
// Values mirror docs/third-party-theming.md ("Which tokens does it use?" and
// "Which controls does it draw?").
#pragma once

#include "config.h"

#include <QColor>
#include <QIcon>
#include <QPixmap>
#include <QRectF>

class QPainter;

namespace hx {

namespace metrics {
// Heights and sizes, logical px.
constexpr int buttonHeight = 36;
constexpr int buttonHeightSmall = 28;
constexpr int inputHeight = 32;
constexpr int checkSize = 18;
constexpr int switchHeight = 20;
constexpr int switchWidth = 40;
constexpr int sliderTrack = 4;
constexpr int sliderKnob = 16;
constexpr int progressHeight = 6;
constexpr int scrollbarWidth = 10;
constexpr int menuItemHeight = 32;
constexpr int menuPadding = 6;
constexpr int listItemHeight = 32;
constexpr int tabHeight = 32;
constexpr int headerHeight = 32;
constexpr int selectionInset = 4; // selection pill inset from the row edges
constexpr int focusRingWidth = 2;
constexpr int focusRingOffset = 2;
constexpr int iconSize = 16;
// Tooltips use Radius::Small, menus and popups Radius::Medium, buttons and
// inputs Radius::Medium (rounded rectangles, not pills).
} // namespace metrics

namespace paint {

// --- colors
QColor withAlpha(const QColor &c, int alpha);
QColor scaleAlpha(const QColor &c, qreal factor);
// `top` composited over `bottom` (straight-alpha colors).
QColor over(const QColor &top, const QColor &bottom);
// Disabled fills and strokes: 50% of the color.
QColor disabled(const QColor &c);
// `c` moved `t` (0..1) of the way toward `target` in RGB, alpha kept.
QColor mixToward(const QColor &c, const QColor &target, qreal t);
// Straight average of two colors, alpha included (`t` = weight of `b`).
QColor blend(const QColor &a, const QColor &b, qreal t);

// --- geometry
qreal deviceRatio(const QPainter *p);
// Snaps every edge of `r` to the device pixel grid.
QRectF alignToPixels(const QRectF &r, qreal dpr);

// `icon` at `size` logical px for a device of ratio `dpr`. Qt 5 has no
// pixmap() taking a ratio: it renders for the application's ratio instead.
QPixmap iconPixmap(const QIcon &icon, const QSize &size, qreal dpr, QIcon::Mode mode = QIcon::Normal,
                   QIcon::State state = QIcon::Off);

// --- shapes. `radius` is in logical px and is clamped to half the short side.
void fillRoundedRect(QPainter *p, const QRectF &r, qreal radius, const QColor &color);
// Border drawn inside `r`, snapped to whole device pixels (1px stays crisp at
// fractional scales). `width` is in logical px.
void strokeRoundedRect(QPainter *p, const QRectF &r, qreal radius, const QColor &color, qreal width = 1.0);
void fillAndStroke(QPainter *p, const QRectF &r, qreal radius, const QColor &fill, const QColor &stroke,
                   qreal strokeWidth = 1.0);

// Hover / pressed overlay in the control's own shape.
void overlay(QPainter *p, const QRectF &r, qreal radius, const QColor &color);

// 2px ring in `color` (borderFocus), `metrics::focusRingOffset` away from the
// control rect `control`, following its radius. Draws outside `control`: the
// caller must have room for offset + width, or clip nothing.
void focusRing(QPainter *p, const QRectF &control, qreal controlRadius, const QColor &color);

// Small soft shadow (knobs, menus): stacked translucent rounded rects, no blur
// pass. `blur` in logical px, `dy` vertical offset, `alpha` peak opacity 0..255.
void softShadow(QPainter *p, const QRectF &r, qreal radius, int blur = 6, qreal dy = 2, int alpha = 60);

} // namespace paint
} // namespace hx
