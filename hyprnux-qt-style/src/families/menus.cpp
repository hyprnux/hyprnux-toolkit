#include "menus.h"

#include "paint.h"
#include "style.h"

#include <QApplication>
#include <QGuiApplication>
#include <QComboBox>
#include <QFontMetrics>
#include <QIcon>
#include <QMenu>
#include <QMenuBar>
#include <QPainter>
#include <QPainterPath>
#include <QStyleOption>
#include <QWidget>

#include <algorithm>
#include <cmath>

namespace hx {

namespace {

constexpr int kPadX = 8;         // menu item content padding, inside the hover pill
constexpr int kColumnGap = 6;    // between check, icon and text columns
constexpr int kCheckColumn = 16; // check / radio column
constexpr int kArrowBox = 12;    // submenu chevron box
constexpr int kAccelGap = 24;    // minimum gap between text and shortcut
constexpr int kMinItemWidth = 120;
constexpr int kSeparatorHeight = 9; // 4px + 1px line + 4px
constexpr int kMenuBorder = 1;
constexpr int kMenuHMargin = 3;     // plus the border: 4px between panel edge and items
constexpr int kMenuVMargin = 1;     // plus the border: 2px above the first item
constexpr int kComboPopupInset = 6; // keeps the square list view out of the rounded corners
constexpr int kHighlightInsetY = 2; // 28px highlight in a 32px item
constexpr qreal kHighlightRadius = 6;
constexpr int kTipFrame = 5;        // QTipLabel adds 1px: 6px of padding
constexpr int kMenuBarItemHeight = 28;

// Dynamic properties recording what this family changed, so unpolish restores
// exactly that.
constexpr const char *kOwnTranslucent = "_hx_menus_translucent";
constexpr const char *kOwnTipFont = "_hx_menus_tip_font";

bool isMenu(const QWidget *w)
{
    return qobject_cast<const QMenu *>(w) != nullptr;
}

bool isComboPopup(const QWidget *w)
{
    return w && w->inherits("QComboBoxPrivateContainer");
}

bool isTipLabel(const QWidget *w)
{
    return w && w->inherits("QTipLabel");
}

bool isPopupSurface(const QWidget *w)
{
    return isMenu(w) || isComboPopup(w) || isTipLabel(w);
}

enum class Direction { Up, Down, Left, Right };

// Chevron of `size` px (long side) centered on `c`, stroked so it stays crisp.
void strokeChevron(QPainter *p, const QPointF &c, qreal size, Direction dir, const QColor &color)
{
    const qreal h = size / 2.0;
    const qreal w = size / 4.0;
    QPolygonF poly;
    switch (dir) {
    case Direction::Right:
        poly << QPointF(c.x() - w, c.y() - h) << QPointF(c.x() + w, c.y()) << QPointF(c.x() - w, c.y() + h);
        break;
    case Direction::Left:
        poly << QPointF(c.x() + w, c.y() - h) << QPointF(c.x() - w, c.y()) << QPointF(c.x() + w, c.y() + h);
        break;
    case Direction::Down:
        poly << QPointF(c.x() - h, c.y() - w) << QPointF(c.x(), c.y() + w) << QPointF(c.x() + h, c.y() - w);
        break;
    case Direction::Up:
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

void strokeCheckMark(QPainter *p, const QRectF &box, const QColor &color)
{
    const QPointF o = box.center() - QPointF(6, 6); // 12px glyph
    QPolygonF poly;
    poly << o + QPointF(1.5, 6.5) << o + QPointF(4.8, 9.8) << o + QPointF(10.5, 2.8);
    p->save();
    p->setRenderHint(QPainter::Antialiasing, true);
    p->setBrush(Qt::NoBrush);
    p->setPen(QPen(color, 1.75, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
    p->drawPolyline(poly);
    p->restore();
}

void fillDot(QPainter *p, const QRectF &box, const QColor &color)
{
    p->save();
    p->setRenderHint(QPainter::Antialiasing, true);
    p->setPen(Qt::NoPen);
    p->setBrush(color);
    p->drawEllipse(box.center(), 3.0, 3.0);
    p->restore();
}

// Mnemonic underlines follow the platform convention: only while Alt is held.
int mnemonicFlags(const HyprnuxStyle &style, const QStyleOption *option, const QWidget *widget)
{
    const bool alt = QGuiApplication::queryKeyboardModifiers() & Qt::AltModifier;
    return alt && style.styleHint(QStyle::SH_UnderlineShortcut, option, widget, nullptr) ? Qt::TextShowMnemonic
                                                                                         : Qt::TextHideMnemonic;
}

bool iconsShown()
{
    return !QCoreApplication::testAttribute(Qt::AA_DontShowIconsInMenus);
}

// The whole popup panel: fill and border, rounded when the window has an alpha
// buffer (its corners are cleared first, whatever the window painted before).
void paintPopupPanel(const HyprnuxStyle &style, QPainter *p, const QRect &rect, const QWidget *widget, Radius radius,
                     const QColor &edge)
{
    const ModeColors &c = HyprnuxStyle::colors();
    const bool alpha = widget && widget->window()->testAttribute(Qt::WA_TranslucentBackground);
    if (alpha) {
        p->save();
        p->setCompositionMode(QPainter::CompositionMode_Source);
        p->fillRect(rect, Qt::transparent);
        p->restore();
    }
    const qreal r = alpha ? HyprnuxStyle::radius(radius) : 0;
    Q_UNUSED(style);
    paint::fillAndStroke(p, rect, r, c.surfacePopup, edge);
}

QSize sectionOrSeparatorSize(const QStyleOptionMenuItem *mi, const QSize &contents)
{
    if (mi->text.isEmpty())
        return QSize(std::max(contents.width(), 1), kSeparatorHeight);
    QFont font = mi->font;
    font.setBold(true);
    const QFontMetrics fm(font);
    return QSize(fm.boundingRect(QRect(), Qt::TextSingleLine | Qt::TextHideMnemonic, mi->text).width() + 2 * kPadX,
                 fm.height() + 12);
}

bool drawSeparator(const QStyleOptionMenuItem *mi, QPainter *p)
{
    const ModeColors &c = HyprnuxStyle::colors();
    const QRect rect = mi->rect;
    const bool rtl = mi->direction == Qt::RightToLeft;
    QRect lineArea = rect.adjusted(kPadX, 0, -kPadX, 0);

    if (!mi->text.isEmpty()) {
        // Section header: small bold label in the secondary color, then the line.
        QFont font = mi->font;
        font.setBold(true);
        const QFontMetrics fm(font);
        const QRect textArea = rect.adjusted(kPadX, 8, -kPadX, 0);
        const int flags = QStyle::visualAlignment(mi->direction, Qt::AlignLeft) | Qt::AlignVCenter | Qt::TextSingleLine
            | Qt::TextHideMnemonic;
        p->save();
        p->setFont(font);
        p->setPen(c.textSecondary);
        p->drawText(textArea, flags, mi->text);
        p->restore();
        const int used = fm.horizontalAdvance(mi->text) + kColumnGap + 2;
        if (rtl)
            lineArea.setRight(lineArea.right() - used);
        else
            lineArea.setLeft(lineArea.left() + used);
        if (lineArea.width() <= 0)
            return true;
        lineArea.setTop(textArea.top());
        lineArea.setHeight(textArea.height());
    }

    const qreal dpr = paint::deviceRatio(p);
    const qreal t = std::max<qreal>(1.0, std::round(dpr)) / dpr; // one device pixel line
    const QRectF line(lineArea.left(), lineArea.center().y() + 0.5 - t / 2, lineArea.width(), t);
    p->fillRect(paint::alignToPixels(line, dpr), c.borderSubtle);
    return true;
}

bool drawMenuItem(const HyprnuxStyle &style, const QStyleOption *option, QPainter *p, const QWidget *widget)
{
    const auto *mi = qstyleoption_cast<const QStyleOptionMenuItem *>(option);
    if (!mi)
        return false;
    if (mi->menuItemType == QStyleOptionMenuItem::EmptyArea)
        return true;
    if (mi->menuItemType == QStyleOptionMenuItem::Separator)
        return drawSeparator(mi, p);

    const ModeColors &c = HyprnuxStyle::colors();
    const QRect rect = mi->rect;
    const bool enabled = mi->state & QStyle::State_Enabled;
    const bool selected = enabled && (mi->state & QStyle::State_Selected);
    const bool sunken = enabled && (mi->state & QStyle::State_Sunken);
    const bool rtl = mi->direction == Qt::RightToLeft;

    if (selected || sunken)
        paint::overlay(p, QRectF(rect).adjusted(0, kHighlightInsetY, 0, -kHighlightInsetY), kHighlightRadius,
                       paint::withAlpha(c.textPrimary, 0x1A));

    const QColor text = enabled ? c.textPrimary : c.textDisabled;
    const QColor secondary = enabled ? c.textSecondary : c.textDisabled;
    const int cy = rect.center().y();
    auto mapped = [&](const QRect &logical) { return QStyle::visualRect(mi->direction, rect, logical); };

    // Layout in logical (left-to-right) coordinates, mirrored when drawing.
    const QRect content = rect.adjusted(kPadX, 0, -kPadX, 0);
    int x = content.left();
    int right = content.right() + 1;

    const bool checkable = mi->menuHasCheckableItems;
    if (checkable) {
        const QRect box(x, cy - kCheckColumn / 2 + 1, kCheckColumn, kCheckColumn);
        if (mi->checked && mi->checkType == QStyleOptionMenuItem::NonExclusive)
            strokeCheckMark(p, mapped(box), text);
        else if (mi->checked && mi->checkType == QStyleOptionMenuItem::Exclusive)
            fillDot(p, mapped(box), text);
        x += kCheckColumn + kColumnGap;
    }

    const int iconExtent = style.pixelMetric(QStyle::PM_SmallIconSize, option, widget);
    if (iconsShown() && mi->maxIconWidth > 0) {
        const int column = std::max(mi->maxIconWidth, iconExtent);
        if (!mi->icon.isNull()) {
            const QIcon::Mode mode = !enabled ? QIcon::Disabled : (selected ? QIcon::Active : QIcon::Normal);
            const QIcon::State state = mi->checked ? QIcon::On : QIcon::Off;
            const qreal dpr = paint::deviceRatio(p);
            const QPixmap pm = paint::iconPixmap(mi->icon, QSize(iconExtent, iconExtent), dpr, mode, state);
            const QRect target = mapped(QRect(x, cy - column / 2, column, column));
            style.drawItemPixmap(p, target, Qt::AlignCenter, pm);
        }
        x += column + kColumnGap;
    }

    if (mi->menuItemType == QStyleOptionMenuItem::SubMenu) {
        const QRect box(right - kArrowBox, cy - kArrowBox / 2, kArrowBox, kArrowBox);
        const QRectF arrow = mapped(box);
        strokeChevron(p, arrow.center(), 8, rtl ? Direction::Left : Direction::Right, secondary);
        right -= kArrowBox + kColumnGap;
    }

    QString label = mi->text;
    QString accelerator;
    const qsizetype tab = label.indexOf(QLatin1Char('\t'));
    if (tab >= 0) {
        accelerator = label.mid(tab + 1);
        label = label.left(tab);
    }

    QFont font = mi->font;
    if (mi->menuItemType == QStyleOptionMenuItem::DefaultItem)
        font.setBold(true);
    const int flags = Qt::AlignVCenter | Qt::TextSingleLine | Qt::TextDontClip | mnemonicFlags(style, option, widget);
    const int hAlign = QStyle::visualAlignment(mi->direction, Qt::AlignLeft);

    p->save();
    p->setFont(font);
    if (!accelerator.isEmpty()) {
        p->setPen(secondary);
        p->drawText(mapped(QRect(x, rect.top(), right - x, rect.height())), flags | QStyle::visualAlignment(mi->direction, Qt::AlignRight),
                    accelerator);
    }
    p->setPen(text);
    p->drawText(mapped(QRect(x, rect.top(), right - x, rect.height())), flags | hAlign, label);
    p->restore();
    return true;
}

bool drawMenuBarItem(const HyprnuxStyle &style, const QStyleOption *option, QPainter *p, const QWidget *widget)
{
    const auto *mi = qstyleoption_cast<const QStyleOptionMenuItem *>(option);
    if (!mi)
        return false;
    const ModeColors &c = HyprnuxStyle::colors();
    const bool enabled = mi->state & QStyle::State_Enabled;
    const bool selected = enabled && (mi->state & QStyle::State_Selected);
    const bool sunken = enabled && (mi->state & QStyle::State_Sunken);

    if (sunken)
        paint::overlay(p, mi->rect, HyprnuxStyle::radius(Radius::Small), c.pressed);
    else if (selected)
        paint::overlay(p, mi->rect, HyprnuxStyle::radius(Radius::Small), c.hover);

    if (!mi->icon.isNull()) {
        const int extent = style.pixelMetric(QStyle::PM_SmallIconSize, option, widget);
        const QIcon::Mode mode = !enabled ? QIcon::Disabled : (selected ? QIcon::Active : QIcon::Normal);
        const QPixmap pm = paint::iconPixmap(mi->icon, QSize(extent, extent), paint::deviceRatio(p), mode,
                                             sunken ? QIcon::On : QIcon::Off);
        style.drawItemPixmap(p, mi->rect, Qt::AlignCenter, pm);
        return true;
    }

    const int flags = Qt::AlignCenter | Qt::TextSingleLine | Qt::TextDontClip | mnemonicFlags(style, option, widget);
    p->save();
    p->setFont(mi->font);
    p->setPen(enabled ? c.textPrimary : c.textDisabled);
    p->drawText(mi->rect, flags, mi->text);
    p->restore();
    return true;
}

bool drawMenuScroller(const QStyleOption *option, QPainter *p)
{
    const ModeColors &c = HyprnuxStyle::colors();
    const bool hot = (option->state & QStyle::State_Enabled) && (option->state & QStyle::State_Selected);
    const Direction dir = (option->state & QStyle::State_DownArrow) ? Direction::Down : Direction::Up;
    strokeChevron(p, QRectF(option->rect).center(), 8, dir, hot ? c.textPrimary : c.textSecondary);
    return true;
}

// A popup that can carry an alpha buffer gets it, so the panel can be rounded.
// Breeze already does this under a compositor; this covers the rest.
void ensureTranslucent(QWidget *w)
{
    if (w->testAttribute(Qt::WA_TranslucentBackground) || w->testAttribute(Qt::WA_WState_Created))
        return;
    w->setAttribute(Qt::WA_TranslucentBackground, true);
    w->setProperty(kOwnTranslucent, true);
}

} // namespace

bool MenusFamily::drawPrimitive(const HyprnuxStyle &style, QStyle::PrimitiveElement element,
                                const QStyleOption *option, QPainter *painter, const QWidget *widget) const
{
    switch (element) {
    case QStyle::PE_PanelMenu:
        paintPopupPanel(style, painter, option->rect, widget, Radius::Medium, style.colors().borderSubtle);
        return true;
    case QStyle::PE_FrameMenu:
        // A QMenu drew its panel already; PE_FrameMenu arrives clipped to the border
        // strips there. Other popup frames (the combo box container) draw it here.
        if (!isMenu(widget))
            paintPopupPanel(style, painter, option->rect, widget, Radius::Medium, style.colors().borderSubtle);
        return true;
    case QStyle::PE_PanelTipLabel:
        paintPopupPanel(style, painter, option->rect, widget, Radius::Small,
                        paint::blend(style.colors().borderSubtle, style.colors().borderEmphasis, 0.5));
        return true;
    default:
        return false;
    }
}

bool MenusFamily::drawControl(const HyprnuxStyle &style, QStyle::ControlElement element, const QStyleOption *option,
                              QPainter *painter, const QWidget *widget) const
{
    switch (element) {
    case QStyle::CE_MenuItem:
        return drawMenuItem(style, option, painter, widget);
    case QStyle::CE_MenuBarItem:
        return drawMenuBarItem(style, option, painter, widget);
    case QStyle::CE_MenuScroller:
        return drawMenuScroller(option, painter);
    default:
        return false;
    }
}

std::optional<int> MenusFamily::pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric metric, const QStyleOption *,
                                            const QWidget *widget) const
{
    if (isMenu(widget)) {
        switch (metric) {
        case QStyle::PM_MenuPanelWidth:
            return kMenuBorder;
        case QStyle::PM_MenuHMargin:
        case QStyle::PM_MenuVMargin:
            return metric == QStyle::PM_MenuHMargin ? kMenuHMargin : kMenuVMargin;
        default:
            return std::nullopt;
        }
    }
    if (qobject_cast<const QMenuBar *>(widget)) {
        switch (metric) {
        case QStyle::PM_MenuBarItemSpacing:
            return 2;
        case QStyle::PM_MenuBarHMargin:
            return 6;
        case QStyle::PM_MenuBarVMargin:
            return 4;
        default:
            return std::nullopt;
        }
    }
    if (isTipLabel(widget) && metric == QStyle::PM_ToolTipLabelFrameWidth)
        return kTipFrame;
    if (isComboPopup(widget) && metric == QStyle::PM_DefaultFrameWidth)
        return kMenuBorder + kComboPopupInset;
    return std::nullopt;
}

std::optional<QSize> MenusFamily::sizeFromContents(const HyprnuxStyle &style, QStyle::ContentsType type,
                                                   const QStyleOption *option, const QSize &contents,
                                                   const QWidget *widget) const
{
    if (type == QStyle::CT_MenuBarItem) {
        return QSize(contents.width() + 2 * kPadX, std::max(contents.height() + 8, kMenuBarItemHeight));
    }
    if (type != QStyle::CT_MenuItem)
        return std::nullopt;
    const auto *mi = qstyleoption_cast<const QStyleOptionMenuItem *>(option);
    if (!mi)
        return std::nullopt;

    switch (mi->menuItemType) {
    case QStyleOptionMenuItem::Separator:
        return sectionOrSeparatorSize(mi, contents);
    case QStyleOptionMenuItem::Normal:
    case QStyleOptionMenuItem::DefaultItem:
    case QStyleOptionMenuItem::SubMenu: {
        QString label = mi->text;
        const qsizetype tab = label.indexOf(QLatin1Char('\t'));
        const bool hasAccelerator = tab >= 0;
        if (hasAccelerator)
            label = label.left(tab);
        QFont font = mi->font;
        if (mi->menuItemType == QStyleOptionMenuItem::DefaultItem)
            font.setBold(true);
        const QFontMetrics fm(font);
        int width = 2 * kPadX + fm.boundingRect(QRect(), Qt::TextHideMnemonic, label).width();
        if (mi->menuHasCheckableItems)
            width += kCheckColumn + kColumnGap;
        if (iconsShown() && mi->maxIconWidth > 0)
            width += std::max(mi->maxIconWidth, style.pixelMetric(QStyle::PM_SmallIconSize, option, widget)) + kColumnGap;
        // Qt adds the shortcut's own width once for the whole menu.
        if (hasAccelerator)
            width += kAccelGap;
        if (mi->menuItemType == QStyleOptionMenuItem::SubMenu)
            width += kArrowBox + kColumnGap;
        return QSize(std::max(width, kMinItemWidth), metrics::menuItemHeight);
    }
    default:
        return std::nullopt;
    }
}

void MenusFamily::polish(const HyprnuxStyle &, QWidget *widget) const
{
    if (!isPopupSurface(widget))
        return;
    ensureTranslucent(widget);

    if (isTipLabel(widget) && !widget->property(kOwnTipFont).toBool()) {
        // Caption size: exactly 12px.
        QFont font = widget->font();
        font.setPixelSize(12);
        widget->setFont(font);
        widget->setProperty(kOwnTipFont, true);
    }
}

void MenusFamily::unpolish(const HyprnuxStyle &, QWidget *widget) const
{
    if (widget->property(kOwnTipFont).toBool()) {
        widget->setFont(QFont());
        widget->setProperty(kOwnTipFont, QVariant());
    }
    if (widget->property(kOwnTranslucent).toBool() && !widget->testAttribute(Qt::WA_WState_Created)) {
        widget->setAttribute(Qt::WA_TranslucentBackground, false);
        widget->setProperty(kOwnTranslucent, QVariant());
    }
}

const Family &menusFamily()
{
    static const MenusFamily family;
    return family;
}

} // namespace hx
