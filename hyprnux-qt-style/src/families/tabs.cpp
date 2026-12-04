#include "tabs.h"

#include "paint.h"
#include "style.h"

#include <QPainter>
#include <QStyleOptionTab>
#include <QStyleOptionTabBarBase>
#include <QStyleOptionTabWidgetFrame>
#include <QTabBar>

#include <algorithm>

namespace hx {

namespace {

constexpr int kPad = 0;                                        // segments touch, no container
constexpr int kThickness = metrics::tabHeight + 2 * kPad;      // tab rect thickness (segment + padding)
constexpr int kTextInset = 12;                                 // text inset inside a segment
constexpr int kMinLength = 64;                                 // minimum tab length with a label
constexpr int kButtonInset = 6;                                // close button distance from the segment edge
constexpr int kPaneGap = 8;                                    // tab bar to pane card
constexpr int kPaneInset = 6;                                  // pane card to page contents
constexpr int kDocGap = 6;                                     // tab bar to page contents in document mode
constexpr int kButtonSpacing = 8;                              // label to close button

bool isVertical(QTabBar::Shape s)
{
    return s == QTabBar::RoundedWest || s == QTabBar::TriangularWest || s == QTabBar::RoundedEast
        || s == QTabBar::TriangularEast;
}

bool isNorth(QTabBar::Shape s)
{
    return s == QTabBar::RoundedNorth || s == QTabBar::TriangularNorth;
}

bool isSouth(QTabBar::Shape s)
{
    return s == QTabBar::RoundedSouth || s == QTabBar::TriangularSouth;
}

bool isWest(QTabBar::Shape s)
{
    return s == QTabBar::RoundedWest || s == QTabBar::TriangularWest;
}

qreal segmentRadius()
{
    return HyprnuxStyle::radius(Radius::Medium);
}

bool drawTabShape(const QStyleOptionTab *tab, QPainter *p)
{
    const ModeColors &c = HyprnuxStyle::colors();
    const QStyle::State state = tab->state;
    const bool enabled = state & QStyle::State_Enabled;
    const bool selected = state & QStyle::State_Selected;
    const bool hover = enabled && (state & QStyle::State_MouseOver);
    const bool pressed = enabled && (state & QStyle::State_Sunken);

    const QRectF seg = QRectF(tab->rect).adjusted(kPad, kPad, -kPad, -kPad);
    if (seg.isEmpty())
        return true;
    const qreal radius = segmentRadius();

    // hyprnux-ui segments are buttons: the selected one a Primary button, the
    // others Ghost.
    if (selected) {
        QColor fill = c.accentStrong;
        if (pressed)
            fill = paint::mixToward(fill, Qt::black, 0.16);
        else if (hover)
            fill = paint::mixToward(fill, HyprnuxStyle::isDark() ? QColor(Qt::white) : QColor(Qt::black), 0.12);
        if (!enabled)
            fill = paint::scaleAlpha(fill, 0.35);
        paint::fillRoundedRect(p, seg, radius, fill);
    } else if (pressed) {
        paint::overlay(p, seg, radius, c.pressed);
    } else if (hover) {
        paint::overlay(p, seg, radius, c.hover);
    }

    // One ring, on the selected segment only. It stays inside the segment: a tab
    // bar clips to its own rect and the segments fill it, so an outside ring
    // would lose its top and bottom edges.
    if (enabled && selected && (state & QStyle::State_HasFocus) && (state & QStyle::State_KeyboardFocusChange))
        paint::strokeRoundedRect(p, seg, radius, c.borderFocus, metrics::focusRingWidth);
    return true;
}

QRect tabBarRect(const HyprnuxStyle &style, const QStyleOptionTabWidgetFrame *f)
{
    QRect rect = f->rect;
    const QSize size = f->tabBarSize;
    if (size.isEmpty())
        return QRect();
    const auto align = Qt::Alignment(style.styleHint(QStyle::SH_TabBar_Alignment, f, nullptr, nullptr));

    QRect bar(QPoint(0, 0), size);
    const QStyleOptionTabWidgetFrame *o = f;
    if (isVertical(o->shape)) {
        bar.setHeight(std::min(bar.height(), rect.height()));
        bar.moveTop(align & Qt::AlignHCenter ? rect.top() + (rect.height() - bar.height()) / 2 : rect.top());
    } else {
        // Corner widgets sit at both ends; the bar lives between them.
        const int left = o->leftCornerWidgetSize.isEmpty() ? 0 : o->leftCornerWidgetSize.width();
        const int right = o->rightCornerWidgetSize.isEmpty() ? 0 : o->rightCornerWidgetSize.width();
        QRect avail = rect;
        avail.setLeft(rect.left() + left);
        avail.setRight(rect.right() - right);
        bar.setWidth(std::min(bar.width(), avail.width()));
        bar.moveLeft(align & Qt::AlignHCenter ? avail.left() + (avail.width() - bar.width()) / 2 : avail.left());
        bar = QStyle::visualRect(o->direction, rect, bar);
    }

    if (isNorth(o->shape))
        bar.moveTop(rect.top());
    else if (isSouth(o->shape))
        bar.moveBottom(rect.bottom());
    else if (isWest(o->shape))
        bar.moveLeft(rect.left());
    else
        bar.moveRight(rect.right());
    return bar;
}

QRect cornerRect(const QStyleOptionTabWidgetFrame *f, bool left)
{
    if (f->tabBarSize.isEmpty() || isVertical(f->shape))
        return QRect();
    const QSize size = left ? f->leftCornerWidgetSize : f->rightCornerWidgetSize;
    if (size.isEmpty())
        return QRect();
    QRect r(QPoint(0, 0), size);
    if (left)
        r.moveLeft(f->rect.left());
    else
        r.moveRight(f->rect.right());
    const int bandTop = isNorth(f->shape) ? f->rect.top() : f->rect.bottom() - f->tabBarSize.height() + 1;
    r.moveTop(bandTop + (f->tabBarSize.height() - r.height()) / 2);
    return QStyle::visualRect(f->direction, f->rect, r);
}

bool documentMode(const QStyleOptionTabWidgetFrame *f)
{
    return f->lineWidth == 0;
}

QRect paneRect(const QStyleOptionTabWidgetFrame *f)
{
    QRect r = f->rect;
    if (f->tabBarSize.isEmpty())
        return r;
    const int gap = documentMode(f) ? 0 : kPaneGap;
    const QSize bar = f->tabBarSize;
    switch (f->shape) {
    case QTabBar::RoundedNorth:
    case QTabBar::TriangularNorth:
        return r.adjusted(0, bar.height() + gap, 0, 0);
    case QTabBar::RoundedSouth:
    case QTabBar::TriangularSouth:
        return r.adjusted(0, 0, 0, -(bar.height() + gap));
    case QTabBar::RoundedWest:
    case QTabBar::TriangularWest:
        return r.adjusted(bar.width() + gap, 0, 0, 0);
    case QTabBar::RoundedEast:
    case QTabBar::TriangularEast:
        return r.adjusted(0, 0, -(bar.width() + gap), 0);
    }
    return r;
}

QRect contentsRect(const QStyleOptionTabWidgetFrame *f)
{
    const QRect pane = paneRect(f);
    if (!documentMode(f))
        return pane.adjusted(kPaneInset, kPaneInset, -kPaneInset, -kPaneInset);
    if (f->tabBarSize.isEmpty())
        return pane;
    switch (f->shape) {
    case QTabBar::RoundedNorth:
    case QTabBar::TriangularNorth:
        return pane.adjusted(0, kDocGap, 0, 0);
    case QTabBar::RoundedSouth:
    case QTabBar::TriangularSouth:
        return pane.adjusted(0, 0, 0, -kDocGap);
    case QTabBar::RoundedWest:
    case QTabBar::TriangularWest:
        return pane.adjusted(kDocGap, 0, 0, 0);
    case QTabBar::RoundedEast:
    case QTabBar::TriangularEast:
        return pane.adjusted(0, 0, -kDocGap, 0);
    }
    return pane;
}

QRect buttonRect(const QStyleOptionTab *tab, bool left)
{
    const QSize size = left ? tab->leftButtonSize : tab->rightButtonSize;
    if (size.isEmpty())
        return QRect();
    const QRect rect = tab->rect;
    QRect r(QPoint(0, 0), size);
    const int inset = kPad + kButtonInset;
    switch (tab->shape) {
    case QTabBar::RoundedNorth:
    case QTabBar::TriangularNorth:
    case QTabBar::RoundedSouth:
    case QTabBar::TriangularSouth:
        if (left)
            r.moveLeft(rect.left() + inset);
        else
            r.moveRight(rect.right() - inset);
        r.moveTop(rect.top() + (rect.height() - r.height()) / 2);
        return QStyle::visualRect(tab->direction, rect, r);
    case QTabBar::RoundedWest:
    case QTabBar::TriangularWest:
        // Rotated text runs bottom to top: the left button is at the bottom.
        r.moveLeft(rect.left() + (rect.width() - r.width()) / 2);
        if (left)
            r.moveBottom(rect.bottom() - inset);
        else
            r.moveTop(rect.top() + inset);
        return r;
    case QTabBar::RoundedEast:
    case QTabBar::TriangularEast:
        r.moveLeft(rect.left() + (rect.width() - r.width()) / 2);
        if (left)
            r.moveTop(rect.top() + inset);
        else
            r.moveBottom(rect.bottom() - inset);
        return r;
    }
    return r;
}

void drawCloseIndicator(const QStyleOption *o, QPainter *p)
{
    const ModeColors &c = HyprnuxStyle::colors();
    const bool enabled = o->state & QStyle::State_Enabled;
    const bool sunken = enabled && (o->state & QStyle::State_Sunken);
    const bool hover = enabled && (o->state & (QStyle::State_Raised | QStyle::State_MouseOver));

    const int side = std::min({o->rect.width(), o->rect.height(), 16});
    QRect disc(0, 0, side, side);
    disc.moveCenter(o->rect.center());
    if (sunken)
        paint::overlay(p, disc, side / 2.0, c.pressed);
    else if (hover)
        paint::overlay(p, disc, side / 2.0, c.hover);

    QColor glyph = (hover || sunken) ? c.textPrimary : c.textSecondary;
    if (!enabled)
        glyph = c.textDisabled;
    // Odd centre keeps the strokes on whole device pixels for a 1px pen.
    const QPointF centre(disc.center().x() + 0.5, disc.center().y() + 0.5);
    const qreal arm = 3.5;
    p->save();
    p->setRenderHint(QPainter::Antialiasing, true);
    QPen pen(glyph, 1.5);
    pen.setCapStyle(Qt::RoundCap);
    p->setPen(pen);
    p->drawLine(centre + QPointF(-arm, -arm), centre + QPointF(arm, arm));
    p->drawLine(centre + QPointF(-arm, arm), centre + QPointF(arm, -arm));
    p->restore();
}

} // namespace

bool TabsFamily::drawPrimitive(const HyprnuxStyle &style, QStyle::PrimitiveElement element,
                               const QStyleOption *option, QPainter *painter, const QWidget *widget) const
{
    switch (element) {
    case QStyle::PE_FrameTabBarBase: {
        // The container of a stand-alone bar (a bar inside a QTabWidget does not
        // draw its base: the widget does, in PE_FrameTabWidget).
        // No container: the segments stand alone.
        return true;
    }
    case QStyle::PE_FrameTabWidget: {
        const auto *f = qstyleoption_cast<const QStyleOptionTabWidgetFrame *>(option);
        if (!f)
            return false;
        if (!documentMode(f)) {
            const QColor fill = style.surface(Tier::Regular, HyprnuxStyle::isTranslucent(widget));
            paint::fillAndStroke(painter, f->rect, HyprnuxStyle::radius(Radius::Medium), fill,
                                 HyprnuxStyle::colors().borderSubtle);
        }
        return true;
    }
    case QStyle::PE_IndicatorTabClose:
        drawCloseIndicator(option, painter);
        return true;
    case QStyle::PE_IndicatorTabTear:
        // The scroll buttons already say the bar continues.
        return true;
    default:
        return false;
    }
}

bool TabsFamily::drawControl(const HyprnuxStyle &style, QStyle::ControlElement element, const QStyleOption *option,
                             QPainter *painter, const QWidget *widget) const
{
    const auto *tab = qstyleoption_cast<const QStyleOptionTab *>(option);
    if (!tab)
        return false;
    switch (element) {
    case QStyle::CE_TabBarTabShape:
        return drawTabShape(tab, painter);
    case QStyle::CE_TabBarTabLabel: {
        // Breeze lays out icon and text (and rotates them for vertical tabs);
        // its focus underline is switched off and the ink chosen per state.
        const ModeColors &c = HyprnuxStyle::colors();
        const bool selected = tab->state & QStyle::State_Selected;
        const bool enabled = tab->state & QStyle::State_Enabled;
        QColor ink = selected ? c.onAccent : c.textPrimary;
        if (!enabled)
            ink = selected ? paint::scaleAlpha(c.onAccent, 0.35) : c.textDisabled;
        QStyleOptionTab copy(*tab);
        copy.state &= ~QStyle::State_HasFocus;
        for (const QPalette::ColorGroup group : {QPalette::Active, QPalette::Inactive})
            for (const QPalette::ColorRole role : {QPalette::WindowText, QPalette::ButtonText, QPalette::Text})
                copy.palette.setColor(group, role, ink);
        // Caption size, Medium weight (hyprnux-ui segment labels).
        painter->save();
        QFont font = painter->font();
        font.setPixelSize(12);
        font.setWeight(QFont::Medium);
        painter->setFont(font);
        style.baseStyle()->drawControl(element, &copy, painter, widget);
        painter->restore();
        return true;
    }
    default:
        return false;
    }
}

std::optional<int> TabsFamily::pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric metric, const QStyleOption *,
                                           const QWidget *) const
{
    switch (metric) {
    case QStyle::PM_TabBarTabHSpace:
        return 2 * (kPad + kTextInset);
    case QStyle::PM_TabBarTabVSpace:
        return 16; // 8px above and below the label
    case QStyle::PM_TabBarTabOverlap:
    case QStyle::PM_TabBarBaseOverlap:
    case QStyle::PM_TabBarBaseHeight:
    case QStyle::PM_TabBarTabShiftHorizontal:
    case QStyle::PM_TabBarTabShiftVertical:
        return 0;
    default:
        return std::nullopt;
    }
}

std::optional<QSize> TabsFamily::sizeFromContents(const HyprnuxStyle &, QStyle::ContentsType type,
                                                  const QStyleOption *option, const QSize &contents,
                                                  const QWidget *) const
{
    if (type == QStyle::CT_TabBarTab) {
        const auto *tab = qstyleoption_cast<const QStyleOptionTab *>(option);
        if (!tab)
            return std::nullopt;
        const bool vertical = isVertical(tab->shape);
        const bool hasText = !tab->text.isEmpty();
        int extra = 0;
        if (hasText && !tab->icon.isNull())
            extra += kButtonSpacing;
        if (!tab->leftButtonSize.isEmpty())
            extra += kButtonSpacing;
        if (!tab->rightButtonSize.isEmpty())
            extra += kButtonSpacing;
        QSize size = contents;
        // `contents` arrives rotated for vertical tabs: width is the thickness.
        if (vertical) {
            size.rheight() += extra;
            size = size.expandedTo(QSize(kThickness, hasText ? kMinLength : kThickness));
        } else {
            size.rwidth() += extra;
            size = size.expandedTo(QSize(hasText ? kMinLength : kThickness, kThickness));
        }
        return size;
    }
    if (type == QStyle::CT_TabWidget) {
        const auto *f = qstyleoption_cast<const QStyleOptionTabWidgetFrame *>(option);
        QSize size = contents;
        if (!f) {
            size += QSize(2 * kPaneInset, 2 * kPaneInset);
            return size;
        }
        if (documentMode(f)) {
            if (isVertical(f->shape))
                size.rwidth() += kDocGap;
            else
                size.rheight() += kDocGap;
            return size;
        }
        size += QSize(2 * kPaneInset, 2 * kPaneInset);
        if (!f->tabBarSize.isEmpty()) {
            if (isVertical(f->shape))
                size.rwidth() += kPaneGap;
            else
                size.rheight() += kPaneGap;
        }
        return size;
    }
    return std::nullopt;
}

std::optional<QRect> TabsFamily::subElementRect(const HyprnuxStyle &style, QStyle::SubElement element,
                                                const QStyleOption *option, const QWidget *) const
{
    switch (element) {
    case QStyle::SE_TabBarTabLeftButton:
    case QStyle::SE_TabBarTabRightButton: {
        const auto *tab = qstyleoption_cast<const QStyleOptionTab *>(option);
        if (!tab)
            return std::nullopt;
        return buttonRect(tab, element == QStyle::SE_TabBarTabLeftButton);
    }
    case QStyle::SE_TabWidgetTabBar:
    case QStyle::SE_TabWidgetTabPane:
    case QStyle::SE_TabWidgetTabContents:
    case QStyle::SE_TabWidgetLeftCorner:
    case QStyle::SE_TabWidgetRightCorner: {
        const auto *f = qstyleoption_cast<const QStyleOptionTabWidgetFrame *>(option);
        if (!f)
            return std::nullopt;
        switch (element) {
        case QStyle::SE_TabWidgetTabBar:
            return tabBarRect(style, f);
        case QStyle::SE_TabWidgetTabPane:
            return paneRect(f);
        case QStyle::SE_TabWidgetTabContents:
            return contentsRect(f);
        case QStyle::SE_TabWidgetLeftCorner:
            return cornerRect(f, true);
        default:
            return cornerRect(f, false);
        }
    }
    default:
        return std::nullopt;
    }
}

const Family &tabsFamily()
{
    static const TabsFamily family;
    return family;
}

} // namespace hx
