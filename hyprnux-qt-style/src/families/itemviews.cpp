#include "itemviews.h"

#include "paint.h"
#include "style.h"

#include <QAbstractItemView>
#include <QDockWidget>
#include <QFrame>
#include <QHeaderView>
#include <QPainter>
#include <QPainterPath>
#include <QStyleOption>
#include <QTableView>
#include <QTreeView>

#include <algorithm>
#include <cmath>
#include <limits>

namespace hx {

namespace {

constexpr int kRowHeight = 32;        // metrics::listItemHeight
constexpr int kPillInsetTarget = 4;   // pill distance from the outer edge of a list
constexpr int kPillInsetSidebar = 12; // same, for a sidebar navigation list
constexpr int kPillInsetMin = 2;
constexpr int kPillInsetVertical = 2; // rows never touch: neighbours keep a 4px gap
constexpr int kTextPadStart = 8;      // glyphs from the pill edge
constexpr int kCellPad = 6;           // text padding of the inner cells of a row
constexpr int kChevron = 8;

// Recorded so unpolish restores exactly what this family changed.
constexpr const char *kOwnHeaderNoAutofill = "_hx_itemviews_header_no_autofill";

const QAbstractItemView *viewOf(const QStyleOption *option, const QWidget *widget)
{
    if (const auto *v = qobject_cast<const QAbstractItemView *>(widget))
        return v;
    if (const auto *vo = qstyleoption_cast<const QStyleOptionViewItem *>(option))
        return qobject_cast<const QAbstractItemView *>(vo->widget);
    return nullptr;
}

// A navigation list (hyprnux-ui nav_item: 12px inset, medium pill): a view in a
// dock or a places view. Everything else is a list row.
bool isSidebarView(const QAbstractItemView *view)
{
    if (!view)
        return false;
    if (view->inherits("KFilePlacesView") || view->inherits("QSidebar") || view->objectName() == QLatin1String("sidebar"))
        return true;
    for (const QWidget *p = view->parentWidget(); p && !p->isWindow(); p = p->parentWidget())
        if (qobject_cast<const QDockWidget *>(p))
            return true;
    return false;
}

// Inset of the pill from the view's edge: the view's own frame counts toward the
// distance from the outer edge.
int pillInset(const QAbstractItemView *view)
{
    const int target = isSidebarView(view) ? kPillInsetSidebar : kPillInsetTarget;
    const int frame = view ? view->frameWidth() : 0;
    return std::clamp(target - frame, kPillInsetMin, target);
}

QPainterPath roundedSides(const QRectF &r, qreal radius, bool left, bool right)
{
    const qreal rad = std::min(radius, std::min(r.width(), r.height()) / 2.0);
    const qreal l = r.left(), t = r.top(), rr = r.right(), b = r.bottom();
    const qreal rl = left ? rad : 0, rrad = right ? rad : 0;
    QPainterPath path;
    path.moveTo(l + rl, t);
    path.lineTo(rr - rrad, t);
    if (right)
        path.arcTo(QRectF(rr - 2 * rad, t, 2 * rad, 2 * rad), 90, -90);
    else
        path.lineTo(rr, t);
    path.lineTo(rr, b - rrad);
    if (right)
        path.arcTo(QRectF(rr - 2 * rad, b - 2 * rad, 2 * rad, 2 * rad), 0, -90);
    else
        path.lineTo(rr, b);
    path.lineTo(l + rl, b);
    if (left)
        path.arcTo(QRectF(l, b - 2 * rad, 2 * rad, 2 * rad), 270, -90);
    else
        path.lineTo(l, b);
    path.lineTo(l, t + rl);
    if (left)
        path.arcTo(QRectF(l, t, 2 * rad, 2 * rad), 180, -90);
    else
        path.lineTo(l, t);
    path.closeSubpath();
    return path;
}

void fillPath(QPainter *p, const QPainterPath &path, const QBrush &brush)
{
    p->save();
    p->setRenderHint(QPainter::Antialiasing, true);
    p->setPen(Qt::NoPen);
    p->setBrush(brush);
    p->drawPath(path);
    p->restore();
}

struct PillShape {
    QRectF rect;
    qreal radius = 0;
    bool roundStart = false; // in visual terms: left / right after the RTL swap
    bool roundEnd = false;
};

// Pill of one cell. `position` tells which part of a multi-cell row this is.
PillShape pillShape(const QStyleOptionViewItem *vo, const QAbstractItemView *view, qreal dpr)
{
    PillShape shape;
    QRectF r(vo->rect);
    const bool table = qobject_cast<const QTableView *>(view) != nullptr;
    if (table) {
        shape.rect = paint::alignToPixels(r, dpr);
        return shape;
    }

    QStyleOptionViewItem::ViewItemPosition position = vo->viewItemPosition;
    if (view && view->selectionBehavior() != QAbstractItemView::SelectRows)
        position = QStyleOptionViewItem::OnlyOne;
    const bool rtl = vo->direction == Qt::RightToLeft;
    const int inset = pillInset(view);

    bool first = false, last = false;
    switch (position) {
    case QStyleOptionViewItem::Beginning:
        first = true;
        break;
    case QStyleOptionViewItem::End:
        last = true;
        break;
    case QStyleOptionViewItem::Middle:
        break;
    case QStyleOptionViewItem::OnlyOne:
    case QStyleOptionViewItem::Invalid:
        first = last = true;
        break;
    }
    // Start = left in LTR, right in RTL.
    const qreal startInset = first ? inset : 0;
    const qreal endInset = last ? inset : 0;
    r.adjust(rtl ? endInset : startInset, kPillInsetVertical, rtl ? -startInset : -endInset, -kPillInsetVertical);

    shape.rect = paint::alignToPixels(r, dpr);
    // hyprnux-ui: nav items are medium pills, list rows medium minus 4.
    const int medium = HyprnuxStyle::radius(Radius::Medium);
    shape.radius = isSidebarView(view) ? medium : std::max(0, medium - 4);
    shape.roundStart = rtl ? last : first; // visual left
    shape.roundEnd = rtl ? first : last;   // visual right
    return shape;
}

void fillPill(QPainter *p, const PillShape &shape, const QBrush &brush)
{
    if (shape.radius <= 0)
        p->fillRect(shape.rect, brush);
    else
        fillPath(p, roundedSides(shape.rect, shape.radius, shape.roundStart, shape.roundEnd), brush);
}

// A Qt Quick list delegate (qqc2-desktop-style's StyleItem, no widget) draws its
// own text, selected in its Kirigami theme's highlightedTextColor, which goes
// with the theme's highlightColor (the scheme's solid Selection fill), not with
// the light pill. The theme is the item's attached Kirigami.Theme object, read
// through its QML property: an item can carry a theme of its own (the color
// scheme previews do). Invalid for anything else.
QColor quickHighlight(const QStyleOption *option, const QWidget *widget)
{
    if (widget || !option->styleObject || !option->styleObject->inherits("QQuickItem"))
        return {};
    const QObjectList children = option->styleObject->children();
    for (const QObject *child : children) {
        if (child->inherits("Kirigami::Platform::PlatformTheme")) {
            const QColor color = child->property("highlightColor").value<QColor>();
            if (color.isValid())
                return color;
        }
    }
    return HyprnuxStyle::colors().accentStrong;
}

bool drawItemPanel(const QStyleOption *option, QPainter *p, const QWidget *widget)
{
    const auto *vo = qstyleoption_cast<const QStyleOptionViewItem *>(option);
    if (!vo)
        return false;
    const ModeColors &c = HyprnuxStyle::colors();
    const QAbstractItemView *view = viewOf(option, widget);

    const QStyle::State state = option->state;
    const bool enabled = state & QStyle::State_Enabled;
    const bool active = state & QStyle::State_Active;
    const bool selected = state & QStyle::State_Selected;
    // A selected row shows no hover change.
    const bool hover = enabled && !selected && (state & QStyle::State_MouseOver)
        && (!view || view->selectionMode() != QAbstractItemView::NoSelection);
    const bool customBackground = vo->backgroundBrush.style() != Qt::NoBrush && !selected;
    const bool alternate = (vo->features & QStyleOptionViewItem::Alternate)
        && !qobject_cast<const QTreeView *>(view); // trees paint the band in PE_PanelItemViewRow

    if (!(hover || selected || customBackground || alternate))
        return true;

    const qreal dpr = paint::deviceRatio(p);
    if (alternate)
        p->fillRect(paint::alignToPixels(QRectF(vo->rect), dpr), c.hover);
    if (!(hover || selected || customBackground))
        return true;

    const PillShape shape = pillShape(vo, view, dpr);
    if (customBackground) {
        p->save();
        p->setBrushOrigin(vo->rect.topLeft());
        fillPill(p, shape, vo->backgroundBrush);
        p->restore();
        if (!hover)
            return true;
    }
    if (selected) {
        QColor color = quickHighlight(option, widget);
        if (!color.isValid())
            color = active ? c.accentContainer : c.pressed;
        if (!enabled)
            color = paint::disabled(color);
        fillPill(p, shape, color);
    }
    if (hover)
        fillPill(p, shape, c.hover);
    return true;
}

bool drawItemRow(const QStyleOption *option, QPainter *p, const QWidget *widget)
{
    const auto *vo = qstyleoption_cast<const QStyleOptionViewItem *>(option);
    if (!vo)
        return false;
    // Selection is a per-cell pill; only the alternate band spans the row.
    if ((vo->features & QStyleOptionViewItem::Alternate) && qobject_cast<const QTreeView *>(widget))
        p->fillRect(paint::alignToPixels(QRectF(vo->rect), paint::deviceRatio(p)), HyprnuxStyle::colors().hover);
    return true;
}

// Horizontal / vertical 1px line in device pixels.
void hairline(QPainter *p, const QRectF &r, const QColor &color)
{
    p->fillRect(paint::alignToPixels(r, paint::deviceRatio(p)), color);
}

qreal lineThickness(const QPainter *p)
{
    const qreal dpr = paint::deviceRatio(p);
    return std::max<qreal>(1.0, std::round(dpr)) / dpr;
}

bool drawHeaderSection(const QStyleOption *option, QPainter *p)
{
    const auto *ho = qstyleoption_cast<const QStyleOptionHeader *>(option);
    if (!ho)
        return false;
    const ModeColors &c = HyprnuxStyle::colors();
    const QRect rect = option->rect;
    const bool enabled = option->state & QStyle::State_Enabled;
    const bool hover = enabled && (option->state & QStyle::State_MouseOver);
    // State_On only marks a section of the selection; only a real press darkens it.
    const bool pressed = enabled && (option->state & QStyle::State_Sunken);
    const bool horizontal = ho->orientation == Qt::Horizontal;
    const bool rtl = option->direction == Qt::RightToLeft;
    const qreal t = lineThickness(p);

    if (pressed)
        p->fillRect(rect, c.pressed);
    else if (hover)
        p->fillRect(rect, c.hover);

    if (horizontal) {
        hairline(p, QRectF(rect.left(), rect.bottom() + 1 - t, rect.width(), t), c.borderSubtle);
        const bool lastSection = ho->position == QStyleOptionHeader::End
            || ho->position == QStyleOptionHeader::OnlyOneSection;
        if (!lastSection) {
            const qreal x = rtl ? rect.left() : rect.right() + 1 - t;
            hairline(p, QRectF(x, rect.top() + 8, t, std::max(0, rect.height() - 16)), c.borderSubtle);
        }
    } else {
        const qreal x = rtl ? rect.left() : rect.right() + 1 - t;
        hairline(p, QRectF(x, rect.top(), t, rect.height()), c.borderSubtle);
        const bool lastSection = ho->position == QStyleOptionHeader::End
            || ho->position == QStyleOptionHeader::OnlyOneSection;
        if (!lastSection)
            hairline(p, QRectF(rect.left() + 8, rect.bottom() + 1 - t, std::max(0, rect.width() - 16), t),
                     c.borderSubtle);
    }
    return true;
}

bool drawHeaderLabel(const HyprnuxStyle &style, const QStyleOption *option, QPainter *p, const QWidget *widget)
{
    const auto *ho = qstyleoption_cast<const QStyleOptionHeader *>(option);
    if (!ho)
        return false;
    const ModeColors &c = HyprnuxStyle::colors();
    QStyleOptionHeader copy(*ho);
    for (QPalette::ColorRole role : {QPalette::ButtonText, QPalette::WindowText, QPalette::Text}) {
        copy.palette.setColor(role, c.textSecondary);
        copy.palette.setColor(QPalette::Disabled, role, c.textDisabled);
    }
    style.baseStyle()->drawControl(QStyle::CE_HeaderLabel, &copy, p, widget);
    return true;
}

bool drawHeaderEmptyArea(const QStyleOption *option, QPainter *p)
{
    if (!(option->state & QStyle::State_Horizontal))
        return true;
    const qreal t = lineThickness(p);
    const QRect r = option->rect;
    hairline(p, QRectF(r.left(), r.bottom() + 1 - t, r.width(), t), HyprnuxStyle::colors().borderSubtle);
    return true;
}

void strokeChevron(QPainter *p, const QPointF &c, Qt::ArrowType dir, const QColor &color)
{
    const qreal h = kChevron / 2.0;
    const qreal w = kChevron / 4.0;
    QPolygonF poly;
    switch (dir) {
    case Qt::RightArrow:
        poly << QPointF(c.x() - w, c.y() - h) << QPointF(c.x() + w, c.y()) << QPointF(c.x() - w, c.y() + h);
        break;
    case Qt::LeftArrow:
        poly << QPointF(c.x() + w, c.y() - h) << QPointF(c.x() - w, c.y()) << QPointF(c.x() + w, c.y() + h);
        break;
    case Qt::DownArrow:
        poly << QPointF(c.x() - h, c.y() - w) << QPointF(c.x(), c.y() + w) << QPointF(c.x() + h, c.y() - w);
        break;
    default: // up
        poly << QPointF(c.x() - h, c.y() + w) << QPointF(c.x(), c.y() - w) << QPointF(c.x() + h, c.y() + w);
        break;
    }
    p->save();
    p->setRenderHint(QPainter::Antialiasing, true);
    p->setBrush(Qt::NoBrush);
    p->setPen(QPen(color, 1.5, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
    p->drawPolyline(poly);
    p->restore();
}

bool drawHeaderArrow(const QStyleOption *option, QPainter *p)
{
    const auto *ho = qstyleoption_cast<const QStyleOptionHeader *>(option);
    Qt::ArrowType dir = Qt::NoArrow;
    if ((option->state & QStyle::State_UpArrow) || (ho && ho->sortIndicator == QStyleOptionHeader::SortUp))
        dir = Qt::UpArrow;
    else if ((option->state & QStyle::State_DownArrow) || (ho && ho->sortIndicator == QStyleOptionHeader::SortDown))
        dir = Qt::DownArrow;
    if (dir == Qt::NoArrow)
        return true;
    const ModeColors &c = HyprnuxStyle::colors();
    strokeChevron(p, QRectF(option->rect).center(), dir,
                  (option->state & QStyle::State_Enabled) ? c.textSecondary : c.textDisabled);
    return true;
}

bool drawBranch(const QStyleOption *option, QPainter *p)
{
    // No tree lines: only the expander chevron of rows that have children.
    if (!(option->state & QStyle::State_Children))
        return true;
    const ModeColors &c = HyprnuxStyle::colors();
    const bool open = option->state & QStyle::State_Open;
    const bool rtl = option->direction == Qt::RightToLeft;
    const bool hot = (option->state & QStyle::State_Enabled) && (option->state & QStyle::State_MouseOver);
    const QColor color = !(option->state & QStyle::State_Enabled) ? c.textDisabled
                                                                 : (hot ? c.textPrimary : c.textSecondary);
    strokeChevron(p, QRectF(option->rect).center(), open ? Qt::DownArrow : (rtl ? Qt::LeftArrow : Qt::RightArrow),
                  color);
    return true;
}

// --- item layout

int textMargin(const HyprnuxStyle &style, const QStyleOptionViewItem *vo, const QWidget *widget)
{
    return style.pixelMetric(QStyle::PM_FocusFrameHMargin, vo, widget) + 1;
}

bool horizontalLayout(const QStyleOptionViewItem *vo)
{
    return vo->decorationPosition == QStyleOptionViewItem::Left || vo->decorationPosition == QStyleOptionViewItem::Right;
}

// How far from the cell's start edge the pill wants the first element to be.
int wantedStartPad(const QStyleOptionViewItem *vo, const QAbstractItemView *view)
{
    if (qobject_cast<const QTableView *>(view))
        return kCellPad + 2;
    const auto pos = vo->viewItemPosition;
    const bool startsRow = pos == QStyleOptionViewItem::Beginning || pos == QStyleOptionViewItem::OnlyOne
        || pos == QStyleOptionViewItem::Invalid
        || (view && view->selectionBehavior() != QAbstractItemView::SelectRows);
    return startsRow ? pillInset(view) + kTextPadStart : kCellPad;
}

int wantedEndPad(const QStyleOptionViewItem *vo, const QAbstractItemView *view)
{
    if (qobject_cast<const QTableView *>(view))
        return kCellPad + 2;
    const auto pos = vo->viewItemPosition;
    const bool endsRow = pos == QStyleOptionViewItem::End || pos == QStyleOptionViewItem::OnlyOne
        || pos == QStyleOptionViewItem::Invalid
        || (view && view->selectionBehavior() != QAbstractItemView::SelectRows);
    return endsRow ? pillInset(view) + kTextPadStart : kCellPad;
}

// Distance of `r`'s start / end edge from the cell's, in start-to-end terms.
int startOffset(const QStyleOptionViewItem *vo, const QRect &r)
{
    return vo->direction == Qt::RightToLeft ? vo->rect.right() - r.right() : r.left() - vo->rect.left();
}

int endOffset(const QStyleOptionViewItem *vo, const QRect &r)
{
    return vo->direction == Qt::RightToLeft ? r.left() - vo->rect.left() : vo->rect.right() - r.right();
}

} // namespace

bool ItemviewsFamily::drawPrimitive(const HyprnuxStyle &, QStyle::PrimitiveElement element,
                                    const QStyleOption *option, QPainter *painter, const QWidget *widget) const
{
    switch (element) {
    case QStyle::PE_PanelItemViewItem:
        return drawItemPanel(option, painter, widget);
    case QStyle::PE_PanelItemViewRow:
        return drawItemRow(option, painter, widget);
    case QStyle::PE_IndicatorBranch:
        return drawBranch(option, painter);
    case QStyle::PE_IndicatorHeaderArrow:
        return drawHeaderArrow(option, painter);
    default:
        return false;
    }
}

bool ItemviewsFamily::drawControl(const HyprnuxStyle &style, QStyle::ControlElement element,
                                  const QStyleOption *option, QPainter *painter, const QWidget *widget) const
{
    switch (element) {
    case QStyle::CE_HeaderSection:
        return drawHeaderSection(option, painter);
    case QStyle::CE_HeaderLabel:
        return drawHeaderLabel(style, option, painter, widget);
    case QStyle::CE_HeaderEmptyArea:
        return drawHeaderEmptyArea(option, painter);
    default:
        return false;
    }
}

std::optional<int> ItemviewsFamily::pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric metric,
                                                const QStyleOption *, const QWidget *) const
{
    if (metric == QStyle::PM_HeaderDefaultSectionSizeVertical)
        return kRowHeight;
    return std::nullopt;
}

std::optional<QSize> ItemviewsFamily::sizeFromContents(const HyprnuxStyle &style, QStyle::ContentsType type,
                                                       const QStyleOption *option, const QSize &contents,
                                                       const QWidget *widget) const
{
    if (type == QStyle::CT_ItemViewItem) {
        const auto *vo = qstyleoption_cast<const QStyleOptionViewItem *>(option);
        if (!vo)
            return std::nullopt;
        QSize size = style.baseStyle()->sizeFromContents(type, option, contents, widget);
        if (horizontalLayout(vo)) {
            size.rwidth() += 2 * kTextPadStart - 4;
            size.setHeight(std::max(size.height(), kRowHeight));
        } else {
            size += QSize(8, 8); // icon grids: room around the tile
        }
        return size;
    }
    if (type == QStyle::CT_HeaderSection) {
        QSize size = style.baseStyle()->sizeFromContents(type, option, contents, widget);
        const auto *ho = qstyleoption_cast<const QStyleOptionHeader *>(option);
        if (ho && ho->orientation == Qt::Horizontal)
            size.setHeight(std::max(size.height(), metrics::headerHeight));
        return size;
    }
    return std::nullopt;
}

std::optional<QRect> ItemviewsFamily::subElementRect(const HyprnuxStyle &style, QStyle::SubElement element,
                                                     const QStyleOption *option, const QWidget *widget) const
{
    if (element != QStyle::SE_ItemViewItemText && element != QStyle::SE_ItemViewItemDecoration
        && element != QStyle::SE_ItemViewItemCheckIndicator)
        return std::nullopt;
    const auto *vo = qstyleoption_cast<const QStyleOptionViewItem *>(option);
    if (!vo || !horizontalLayout(vo))
        return std::nullopt; // icon grids keep the base layout (centered tiles)

    QStyle *base = style.baseStyle();
    const QRect text = base->subElementRect(QStyle::SE_ItemViewItemText, option, widget);
    const QRect decoration = base->subElementRect(QStyle::SE_ItemViewItemDecoration, option, widget);
    const QRect check = base->subElementRect(QStyle::SE_ItemViewItemCheckIndicator, option, widget);
    const QAbstractItemView *view = viewOf(option, widget);
    const int tm = textMargin(style, vo, widget);
    // `Left` is logical: the decoration leads the text, on the right in RTL.
    const bool leadingDecoration = vo->decorationPosition == QStyleOptionViewItem::Left;

    // Where the first drawn element starts now, measured from the cell start.
    int first = std::numeric_limits<int>::max();
    if (vo->features & QStyleOptionViewItem::HasCheckIndicator)
        first = std::min(first, startOffset(vo, check));
    if ((vo->features & QStyleOptionViewItem::HasDecoration) && leadingDecoration)
        first = std::min(first, startOffset(vo, decoration));
    if (vo->features & QStyleOptionViewItem::HasDisplay)
        first = std::min(first, startOffset(vo, text) + tm);
    if (first == std::numeric_limits<int>::max())
        first = startOffset(vo, text) + tm;
    const int shift = wantedStartPad(vo, view) - first; // toward the interior when positive
    const int dx = vo->direction == Qt::RightToLeft ? -shift : shift;

    QRect result;
    switch (element) {
    case QStyle::SE_ItemViewItemCheckIndicator:
        result = check.translated(dx, 0);
        break;
    case QStyle::SE_ItemViewItemDecoration:
        result = decoration.translated(dx, 0);
        break;
    default: {
        result = text;
        if (vo->direction == Qt::RightToLeft)
            result.setRight(result.right() + dx);
        else
            result.setLeft(result.left() + dx);
        // Keep the tail of the text inside the pill as well.
        const int tail = endOffset(vo, result) - tm;
        const int missing = wantedEndPad(vo, view) - tail;
        if (missing > 0) {
            if (vo->direction == Qt::RightToLeft)
                result.setLeft(result.left() + missing);
            else
                result.setRight(result.right() - missing);
        }
        break;
    }
    }
    return result;
}

std::optional<int> ItemviewsFamily::styleHint(const HyprnuxStyle &, QStyle::StyleHint hint, const QStyleOption *,
                                              const QWidget *, QStyleHintReturn *) const
{
    if (hint == QStyle::SH_Table_GridLineColor)
        return int(HyprnuxStyle::colors().borderSubtle.rgba());
    return std::nullopt;
}

void ItemviewsFamily::polish(const HyprnuxStyle &, QWidget *widget) const
{
    // Headers paint their viewport with the opaque Button color; flat headers
    // must let the card behind them show.
    auto *header = qobject_cast<QHeaderView *>(widget);
    if (!header || !header->viewport() || !header->viewport()->autoFillBackground())
        return;
    header->viewport()->setAutoFillBackground(false);
    header->setProperty(kOwnHeaderNoAutofill, true);
}

void ItemviewsFamily::unpolish(const HyprnuxStyle &, QWidget *widget) const
{
    auto *header = qobject_cast<QHeaderView *>(widget);
    if (!header || !header->property(kOwnHeaderNoAutofill).toBool())
        return;
    if (header->viewport())
        header->viewport()->setAutoFillBackground(true);
    header->setProperty(kOwnHeaderNoAutofill, QVariant());
}

const Family &itemviewsFamily()
{
    static const ItemviewsFamily family;
    return family;
}

} // namespace hx
