#include "surfaces.h"

#include "paint.h"
#include "style.h"

#include <QAbstractItemView>
#include <QAbstractScrollArea>
#include <QDockWidget>
#include <QFrame>
#include <QGraphicsView>
#include <QMenuBar>
#include <QPainter>
#include <QPlainTextEdit>
#include <QRegion>
#include <QScrollBar>
#include <QStatusBar>
#include <QStyleOption>
#include <QTextEdit>
#include <QToolBar>

#include <algorithm>
#include <cmath>

namespace hx {

namespace {

// Dynamic properties recording what this family changed on a widget.
constexpr const char *kOwnStyledBackground = "_hx_surfaces_styled_bg";
constexpr const char *kOwnRaisedFrame = "_hx_surfaces_raised_frame";
constexpr const char *kOwnNoAutofill = "_hx_surfaces_no_autofill";
constexpr const char *kOwnFrameworkFrame = "_hx_surfaces_framework_frame";
constexpr const char *kOwnSystemBackground = "_hx_surfaces_system_bg";
constexpr const char *kOwnSceneBrush = "_hx_surfaces_scene_brush";

constexpr int kToolBarItemSpacing = 4;
constexpr int kToolBarItemMargin = 4;

bool insideDock(const QWidget *w);

bool isThinSurface(const QWidget *w)
{
    if (!w || w->isWindow())
        return false;
    return qobject_cast<const QToolBar *>(w) || qobject_cast<const QMenuBar *>(w) || qobject_cast<const QDockWidget *>(w)
        || qobject_cast<const QStatusBar *>(w);
}

// The one place that knows a KDE framework view class by name. KItemListContainer
// is the item view of Dolphin (files and folders) and of every app using KItemViews'
// kitemviews: a QAbstractScrollArea with no frame whose viewport does not autofill, so
// none of the generic signals (frame shape, viewport background) says "content
// card". Only framework classes belong here, never an application's own.
bool isFrameworkContentView(const QWidget *w)
{
    return w && w->inherits("KItemListContainer") && !insideDock(w);
}

// Fill of the Regular card: the tier over the window's own tint, the same
// density the ring and the autofilled viewports of the other cards end up with.
QColor cardFill(const QWidget *w)
{
    const bool translucent = HyprnuxStyle::isTranslucent(w);
    const QColor regular = HyprnuxStyle::surface(Tier::Regular, translucent);
    return translucent ? paint::over(regular, HyprnuxStyle::surface(Tier::Base, true)) : regular;
}

// Frame width of a card: enough that the square viewport corner stays inside the
// rounded shape (the corner arc is 0.29 x radius deep on the diagonal).
int cardFrameWidth()
{
    return std::max(2, int(std::ceil(HyprnuxStyle::radius(Radius::Medium) * 0.3)));
}

bool insideDock(const QWidget *w)
{
    for (const QWidget *p = w->parentWidget(); p && !p->isWindow(); p = p->parentWidget())
        if (qobject_cast<const QDockWidget *>(p))
            return true;
    return false;
}

// The card of a scroll area (item view, text view): rounded panel, fill around the viewport.
bool drawScrollAreaCard(const HyprnuxStyle &style, const QStyleOption *option, QPainter *p,
                        const QAbstractScrollArea *area)
{
    if (style.pixelMetric(QStyle::PM_DefaultFrameWidth, option, area) <= 0)
        return true; // Breeze decided this view sits flush, without a frame
    const ModeColors &c = HyprnuxStyle::colors();
    const QRect rect = option->rect;
    const qreal radius = HyprnuxStyle::radius(Radius::Medium);
    const bool enabled = option->state & QStyle::State_Enabled;

    const QWidget *viewport = area->viewport();
    const bool ownFill = viewport && viewport->autoFillBackground();
    if (ownFill || isFrameworkContentView(area)) {
        QColor fill = ownFill
            ? viewport->palette().color(enabled ? QPalette::Active : QPalette::Disabled, viewport->backgroundRole())
            : cardFill(area);
        if (fill.alpha() > 0) {
            // Everything the scroll area paints itself sits outside of these: the
            // viewport fills its own rect, and Breeze paints the viewport color
            // behind the scrollbar containers.
            // A view whose viewport paints nothing gets the fill under the viewport
            // as well: the items are drawn over it.
            QRegion ring(rect);
            if (ownFill) {
                ring -= viewport->geometry();
                for (const char *name : {"qt_scrollarea_vcontainer", "qt_scrollarea_hcontainer"}) {
                    const QWidget *container = area->findChild<QWidget *>(QLatin1String(name));
                    if (container && container->isVisible())
                        ring -= container->geometry();
                }
            }
            p->save();
            p->setClipRegion(ring, Qt::IntersectClip);
            // Nothing is painted under such a view (its viewport has no system
            // background), so the fill is the final density, written as is.
            if (!ownFill)
                p->setCompositionMode(QPainter::CompositionMode_Source);
            paint::fillRoundedRect(p, rect, radius, fill);
            p->restore();
        }
    }

    paint::strokeRoundedRect(p, rect, radius, c.borderSubtle);

    const bool textInput = qobject_cast<const QTextEdit *>(area) || qobject_cast<const QPlainTextEdit *>(area);
    if (textInput && enabled && (option->state & QStyle::State_HasFocus))
        paint::strokeRoundedRect(p, rect, radius, c.borderFocus, metrics::focusRingWidth);
    return true;
}

bool drawFrame(const HyprnuxStyle &style, const QStyleOption *option, QPainter *p, const QWidget *widget)
{
    if (const auto *area = qobject_cast<const QAbstractScrollArea *>(widget))
        return drawScrollAreaCard(style, option, p, area);
    // A generic panel (a label with a frame, ...): the card edge without a fill.
    if (!(option->state & (QStyle::State_Sunken | QStyle::State_Raised)))
        return true;
    paint::strokeRoundedRect(p, option->rect, HyprnuxStyle::radius(Radius::Small), HyprnuxStyle::colors().borderSubtle);
    return true;
}

bool drawGroupBoxFrame(const QStyleOption *option, QPainter *p)
{
    const auto *frame = qstyleoption_cast<const QStyleOptionFrame *>(option);
    if (frame && (frame->features & QStyleOptionFrame::Flat))
        return true;
    const ModeColors &c = HyprnuxStyle::colors();
    const qreal radius = HyprnuxStyle::radius(Radius::Medium);
    p->save();
    p->setClipRegion(option->rect); // Qt clips out the title; it is painted over the frame
    paint::fillAndStroke(p, option->rect, radius, c.hover, c.borderSubtle);
    p->restore();
    return true;
}

bool drawFloatingDockFrame(const QStyleOption *option, QPainter *p)
{
    paint::strokeRoundedRect(p, option->rect, HyprnuxStyle::radius(Radius::Small), HyprnuxStyle::colors().borderSubtle);
    return true;
}

bool drawThinSurface(const HyprnuxStyle &style, const QStyleOption *option, QPainter *p, const QWidget *widget)
{
    if (!isThinSurface(widget))
        return false;
    p->save();
    p->setCompositionMode(QPainter::CompositionMode_Source);
    p->fillRect(option->rect, style.surface(Tier::Thin, HyprnuxStyle::isTranslucent(widget)));
    p->restore();
    // A dock hosting a navigation list is a sidebar: hyprnux-ui lays a flat black
    // tint over Thin (8% dark, 6% light), no shadow.
    if (qobject_cast<const QDockWidget *>(widget) && widget->findChild<QAbstractItemView *>())
        p->fillRect(option->rect, QColor(0, 0, 0, HyprnuxStyle::isDark() ? 0x14 : 0x0F));
    return true;
}

} // namespace

bool SurfacesFamily::drawPrimitive(const HyprnuxStyle &style, QStyle::PrimitiveElement element,
                                   const QStyleOption *option, QPainter *painter, const QWidget *widget) const
{
    switch (element) {
    case QStyle::PE_Widget:
        return drawThinSurface(style, option, painter, widget);
    case QStyle::PE_Frame:
        return drawFrame(style, option, painter, widget);
    case QStyle::PE_FrameGroupBox:
        return drawGroupBoxFrame(option, painter);
    case QStyle::PE_FrameDockWidget:
        return drawFloatingDockFrame(option, painter);
    case QStyle::PE_FrameStatusBarItem:
    case QStyle::PE_PanelScrollAreaCorner:
    case QStyle::PE_PanelToolBar:
    case QStyle::PE_PanelMenuBar:
        return true; // flat: the tier tint of the bar itself is the surface
    default:
        return false;
    }
}

bool SurfacesFamily::drawControl(const HyprnuxStyle &style, QStyle::ControlElement element, const QStyleOption *option,
                                 QPainter *painter, const QWidget *widget) const
{
    // Breeze draws (or skips) the frame of this view itself instead of asking for PE_Frame.
    if (element == QStyle::CE_ShapedFrame && isFrameworkContentView(widget))
        return drawFrame(style, option, painter, widget);
    return false;
}

std::optional<int> SurfacesFamily::pixelMetric(const HyprnuxStyle &style, QStyle::PixelMetric metric,
                                               const QStyleOption *option, const QWidget *widget) const
{
    switch (metric) {
    case QStyle::PM_DefaultFrameWidth:
        if (isFrameworkContentView(widget))
            return cardFrameWidth();
        if (qobject_cast<const QAbstractScrollArea *>(widget)) {
            // Breeze frames only the views it wants framed; keep its decision.
            return style.baseStyle()->pixelMetric(metric, option, widget) > 0 ? cardFrameWidth() : 0;
        }
        return std::nullopt;
    case QStyle::PM_ToolBarItemSpacing:
        return kToolBarItemSpacing;
    case QStyle::PM_ToolBarItemMargin:
        return kToolBarItemMargin;
    default:
        return std::nullopt;
    }
}

void SurfacesFamily::polish(const HyprnuxStyle &, QWidget *widget) const
{
    if (isThinSurface(widget) && !widget->testAttribute(Qt::WA_StyledBackground)) {
        widget->setAttribute(Qt::WA_StyledBackground, true);
        widget->setProperty(kOwnStyledBackground, true);
    }
    // Qt skips the whole background pass (PE_Widget included) of a widget that
    // says it has no system background; Dolphin's docks do.
    if (isThinSurface(widget) && widget->testAttribute(Qt::WA_NoSystemBackground)) {
        widget->setAttribute(Qt::WA_NoSystemBackground, false);
        widget->setProperty(kOwnSystemBackground, true);
    }

    auto *area = qobject_cast<QAbstractScrollArea *>(widget);
    if (!area)
        return;

    // Breeze's frame shadow widgets only paint on StyledPanel|Sunken frames and
    // would draw a small-radius outline over the card.
    if (area->frameStyle() == (QFrame::StyledPanel | QFrame::Sunken)) {
        area->setFrameShadow(QFrame::Raised);
        area->setProperty(kOwnRaisedFrame, true);
    }

    if (isFrameworkContentView(area) && area->frameShape() == QFrame::NoFrame) {
        area->setFrameShape(QFrame::StyledPanel);
        area->setFrameShadow(QFrame::Raised);
        area->setProperty(kOwnFrameworkFrame, true);
    }
    // The items are drawn by a QGraphicsView whose viewport declares no system
    // background and whose scene has no brush: nothing fills the card under the
    // items, so the fill is handed to the view as its background brush.
    if (isFrameworkContentView(area)) {
        if (auto *view = qobject_cast<QGraphicsView *>(area->viewport())) {
            if (!area->property(kOwnSceneBrush).isValid())
                area->setProperty(kOwnSceneBrush, view->backgroundBrush());
            view->setBackgroundBrush(cardFill(area));
        }
    }

    // A frameless view in a dock shows the dock's Thin tint, not a second layer.
    QWidget *viewport = area->viewport();
    if (viewport && area->frameShape() == QFrame::NoFrame && viewport->autoFillBackground() && insideDock(area)) {
        viewport->setAutoFillBackground(false);
        area->setProperty(kOwnNoAutofill, true);
    }
}

void SurfacesFamily::unpolish(const HyprnuxStyle &, QWidget *widget) const
{
    if (widget->property(kOwnSystemBackground).toBool()) {
        widget->setAttribute(Qt::WA_NoSystemBackground, true);
        widget->setProperty(kOwnSystemBackground, QVariant());
    }
    if (widget->property(kOwnStyledBackground).toBool()) {
        widget->setAttribute(Qt::WA_StyledBackground, false);
        widget->setProperty(kOwnStyledBackground, QVariant());
    }
    auto *area = qobject_cast<QAbstractScrollArea *>(widget);
    if (!area)
        return;
    if (area->property(kOwnSceneBrush).isValid()) {
        if (auto *view = qobject_cast<QGraphicsView *>(area->viewport()))
            view->setBackgroundBrush(area->property(kOwnSceneBrush).value<QBrush>());
        area->setProperty(kOwnSceneBrush, QVariant());
    }
    if (area->property(kOwnFrameworkFrame).toBool()) {
        area->setFrameShape(QFrame::NoFrame);
        area->setFrameShadow(QFrame::Plain);
        area->setProperty(kOwnFrameworkFrame, QVariant());
    }
    if (area->property(kOwnRaisedFrame).toBool()) {
        area->setFrameShadow(QFrame::Sunken);
        area->setProperty(kOwnRaisedFrame, QVariant());
    }
    if (area->property(kOwnNoAutofill).toBool()) {
        if (QWidget *viewport = area->viewport())
            viewport->setAutoFillBackground(true);
        area->setProperty(kOwnNoAutofill, QVariant());
    }
}

const Family &surfacesFamily()
{
    static const SurfacesFamily family;
    return family;
}

} // namespace hx
