#include "style.h"

#include "families/family.h"
#include "palette.h"
#include "quick.h"

#include <QApplication>
#include <QEvent>
#include <QDialog>
#include <QPainter>
#include <QStyleOption>
#include <QWidget>
#ifdef HX_HAVE_QUICK
#include <QQuickWidget>
#include <QQuickWindow>
#endif

#include <algorithm>
#include <iterator>

namespace hx {

namespace {

// Dynamic properties recording what the style itself changed on a widget, so
// unpolish restores exactly that and never touches what the app set.
constexpr const char *kOwnTranslucent = "_hx_translucent";
// Setting WA_TranslucentBackground also sets WA_NoSystemBackground, and clearing
// it does not: recorded when the style's translucency was what set it.
constexpr const char *kOwnNoBackground = "_hx_no_system_background";
constexpr const char *kOwnPalette = "_hx_window_palette";
constexpr const char *kNoAutofill = "_hx_no_autofill";

// The application-wide Qt UI effects that reduceMotion turns off.
constexpr Qt::UIEffect kMotionEffects[] = {Qt::UI_AnimateMenu,    Qt::UI_FadeMenu,    Qt::UI_AnimateCombo,
                                           Qt::UI_AnimateTooltip, Qt::UI_FadeTooltip, Qt::UI_AnimateToolBox};

Tier windowTier(const QWidget *w)
{
    const Qt::WindowType type = w->windowType();
    if (type == Qt::Popup || type == Qt::ToolTip)
        return Tier::Popup;
    if (qobject_cast<const QDialog *>(w))
        return Tier::Thick;
    return Tier::Base;
}

// QOpenGLWidget content is the app's own GL drawing, with no clear color we can
// make transparent. (QQuickWidget content is handled: src/quick.h.)
bool hostsOpenGl(const QWidget *w)
{
    if (w->inherits("QOpenGLWidget"))
        return true;
    const auto children = w->findChildren<QWidget *>();
    return std::any_of(children.cbegin(), children.cend(), [](const QWidget *c) { return c->inherits("QOpenGLWidget"); });
}

// Only real top-levels get an alpha buffer, and only while their native window
// does not exist yet (the buffer format is fixed at creation).
bool eligibleForGlass(const QWidget *w)
{
    switch (w->windowType()) {
    case Qt::Popup:
    case Qt::ToolTip:
    case Qt::SplashScreen: // (Qt::Desktop is a no-op since Qt 6)
#if QT_VERSION < QT_VERSION_CHECK(6, 0, 0)
    case Qt::Desktop:
#endif
        return false;
    default:
        break;
    }
    return !w->windowHandle() && !w->testAttribute(Qt::WA_WState_Created);
}

// Style pieces asked in family order until one answers.
template<typename Result, typename Ask>
std::optional<Result> askFamilies(Ask ask)
{
    for (const Family *f : families())
        if (std::optional<Result> r = ask(*f))
            return r;
    return std::nullopt;
}

} // namespace

HyprnuxStyle::HyprnuxStyle(QStyle *base)
    : QProxyStyle(base)
    , m_quick(new QuickGlass(this))
{
    Q_ASSERT(base && !qobject_cast<HyprnuxStyle *>(base));
    // Qt emboldens faces FreeType does not flag bold when Bold or heavier
    // is asked for: even a variable font's own Bold instance. With
    // QT_NO_SYNTHESIZED_BOLD set, Bold draws the real Bold face, as GTK
    // does for DM Sans. Process-wide and inherited by child processes:
    // a family with no bold face at all (some CJK fallbacks) draws regular
    // where Pango would still embolden it. Font engines read it as they
    // are created, so it must be set before the first text.
    if (!qEnvironmentVariableIsSet("QT_NO_SYNTHESIZED_BOLD"))
        qputenv("QT_NO_SYNTHESIZED_BOLD", "1");
    // As early as possible: a Qt Quick window created from here on takes an
    // alpha buffer from the translucent Kirigami color.
    m_quick->syncScheme();
    connect(&Config::instance(), &Config::changed, this, &HyprnuxStyle::applyLive);
    // QWidget::setVisible creates the native window *before* it polishes the
    // widget, so polish() is too late for a window that is simply show()n.
    // QEvent::Create is sent at the end of the QWidget constructor, early enough.
    if (QCoreApplication *app = QCoreApplication::instance())
        app->installEventFilter(this);
}

HyprnuxStyle::~HyprnuxStyle() = default;

bool HyprnuxStyle::isTranslucent(const QWidget *w)
{
    return w && w->window()->testAttribute(Qt::WA_TranslucentBackground);
}

// --- palette

QPalette HyprnuxStyle::makePalette() const
{
    m_paletteGlass = Config::instance().glassActive();
    m_palette = buildPalette(Config::instance());
    m_paletteValid = true;
    return m_palette;
}

QPalette HyprnuxStyle::standardPalette() const
{
    return makePalette();
}

void HyprnuxStyle::polish(QPalette &palette)
{
    palette = makePalette();
}

// --- widgets

bool HyprnuxStyle::eventFilter(QObject *watched, QEvent *event)
{
    if (!watched->isWidgetType()) {
#ifdef HX_HAVE_QUICK
        if (event->type() == QEvent::DynamicPropertyChange || event->type() == QEvent::PlatformSurface)
            if (auto *scene = qobject_cast<QQuickWindow *>(watched))
                m_quick->windowEvent(scene, event);
#endif
        return QProxyStyle::eventFilter(watched, event);
    }
    const QEvent::Type type = event->type();
    if (type == QEvent::Create) {
        auto *widget = static_cast<QWidget *>(watched);
        if (widget->isWindow())
            makeTranslucent(widget);
        // Every widget: some (KDE panels) copy the application palette when they
        // are built, so a foreign palette has to go before they exist.
        reclaimPalette();
    } else if (type == QEvent::ApplicationPaletteChange) {
        // The application itself is not filtered, its widgets are (all of them
        // get the event). The palette is already the new one; taking it back
        // right here keeps it from reaching what is built next.
        reclaimPalette();
    }
    return QProxyStyle::eventFilter(watched, event);
}

namespace {

constexpr int kMaxReclaims = 6;

bool sameRoles(const QPalette &a, const QPalette &b)
{
    for (const auto role : {QPalette::Window, QPalette::WindowText, QPalette::Base, QPalette::Text, QPalette::Button,
                            QPalette::ButtonText, QPalette::Highlight, QPalette::HighlightedText})
        if (a.color(QPalette::Active, role) != b.color(QPalette::Active, role))
            return false;
    return true;
}

} // namespace

// KDE applications set their own application palette early, before the windows
// exist (KStyleManager / KColorScheme: kdeglobals, else the stock Breeze Light
// whatever the system mode is), which replaces the one polish(QPalette&) gave.
// That palette is opaque and may be the wrong mode, so surfaces would lose
// their tints and text could sit dark-on-dark. Worse, panels such as Dolphin's
// Places and Folders copy the text color out of the palette when they are
// built and keep it: it has to be ours by then, so this runs synchronously, on
// the palette change itself and on the creation of any widget. Hyprnux owns
// the appearance: the palette is put back. A kdeglobals written from the same
// values (tools/write-kdeglobals.py) already carries our text colors; the
// surfaces come from the tier tokens either way, never from the alpha of a KDE
// color.
void HyprnuxStyle::reclaimPalette()
{
    if (m_applying || !qobject_cast<QApplication *>(QCoreApplication::instance()))
        return;
    if (!m_paletteValid)
        makePalette();
    if (sameRoles(QApplication::palette(), m_palette)) {
        m_reclaims = 0;
        return;
    }
    // An app that answers every palette change with its own would ping-pong
    // with us forever: after a few rounds it wins.
    if (m_reclaims >= kMaxReclaims) {
        if (m_reclaims++ == kMaxReclaims)
            qWarning("hyprnux style: the application keeps replacing the palette, leaving it alone");
        return;
    }
    ++m_reclaims;
    const QPalette foreign = QApplication::palette();
    m_applying = true;
    QApplication::setPalette(m_palette);
    followApplicationPalette(foreign, m_palette);
    m_applying = false;
}

// Some widgets keep a copy of the application palette in their own palette:
// Dolphin's Places and Folders panels take Text from WindowText to make their
// viewport transparent, KDE toolbars set a header palette. A copy made before
// the application palette changed (a mode switch, a foreign palette taken back)
// would keep showing the old mode's text color, so every entry that still
// equals the old application palette follows the new one. Entries an app chose
// for itself differ from the application palette and are left alone.
void HyprnuxStyle::followApplicationPalette(const QPalette &before, const QPalette &now)
{
    constexpr QPalette::ColorGroup groups[] = {QPalette::Active, QPalette::Inactive, QPalette::Disabled};
    const QList<QWidget *> widgets = QApplication::allWidgets();
    for (QWidget *w : widgets) {
        if (!w->testAttribute(Qt::WA_SetPalette) || w->property(kOwnPalette).toBool())
            continue;
        QPalette p = w->palette();
        bool changed = false;
        for (const auto group : groups) {
            for (int r = 0; r < QPalette::NColorRoles; ++r) {
                const auto role = static_cast<QPalette::ColorRole>(r);
                if (p.isBrushSet(group, role) && p.brush(group, role) == before.brush(group, role)
                    && before.brush(group, role) != now.brush(group, role)) {
                    p.setBrush(group, role, now.brush(group, role));
                    changed = true;
                }
            }
        }
        if (changed)
            w->setPalette(p);
    }
}

void HyprnuxStyle::makeTranslucent(QWidget *window)
{
    if (window->testAttribute(Qt::WA_TranslucentBackground) || !Config::instance().glassActive()
        || !eligibleForGlass(window))
        return;
    const bool hadNoBackground = window->testAttribute(Qt::WA_NoSystemBackground);
    window->setAttribute(Qt::WA_TranslucentBackground, true);
    window->setProperty(kOwnTranslucent, true);
    if (!hadNoBackground)
        window->setProperty(kOwnNoBackground, true);
}

// A window given back its opaque background paints it again (without this, the
// areas no child fills show the uninitialized buffer, black).
void HyprnuxStyle::dropTranslucent(QWidget *window)
{
    window->setAttribute(Qt::WA_TranslucentBackground, false);
    window->setProperty(kOwnTranslucent, QVariant());
    if (window->property(kOwnNoBackground).toBool()) {
        window->setAttribute(Qt::WA_NoSystemBackground, false);
        window->setProperty(kOwnNoBackground, QVariant());
    }
}

void HyprnuxStyle::polish(QApplication *app)
{
    m_quick->syncScheme();
    QProxyStyle::polish(app);
    applyMotion();
    m_quick->announceScheme();
}

void HyprnuxStyle::unpolish(QApplication *app)
{
    // Leaving the style: the application gets its own UI effects back.
    if (m_motionReduced) {
        m_motionReduced = false;
        for (std::size_t i = 0; i < std::size(kMotionEffects); ++i)
            QApplication::setEffectEnabled(kMotionEffects[i], m_effectsBefore[i]);
    }
    QProxyStyle::unpolish(app);
}

void HyprnuxStyle::polish(QWidget *widget)
{
    QProxyStyle::polish(widget);
    applyToWidget(widget);
}

void HyprnuxStyle::unpolish(QWidget *widget)
{
    revertWidget(widget);
    QProxyStyle::unpolish(widget);
}

void HyprnuxStyle::applyToWidget(QWidget *widget)
{
    if (widget->isWindow())
        polishWindow(widget);
    else
        polishChild(widget);
    for (const Family *f : families())
        f->polish(*this, widget);
}

void HyprnuxStyle::revertWidget(QWidget *widget)
{
    for (const Family *f : families())
        f->unpolish(*this, widget);

    if (widget->property(kOwnTranslucent).toBool() && !widget->testAttribute(Qt::WA_WState_Created))
        dropTranslucent(widget);
    if (widget->property(kOwnPalette).toBool()) {
        widget->setPalette(QPalette());
        widget->setProperty(kOwnPalette, QVariant());
    }
    if (widget->property(kNoAutofill).toBool()) {
        widget->setAutoFillBackground(true);
        widget->setProperty(kNoAutofill, QVariant());
    }
#ifdef HX_HAVE_QUICK
    if (auto *quick = qobject_cast<QQuickWidget *>(widget))
        m_quick->unpolishQuickWidget(quick);
#endif
}

void HyprnuxStyle::polishWindow(QWidget *window)
{
    const Config &config = Config::instance();
    // The application name may have arrived after the palette was built.
    if (!m_applying && m_paletteGlass != config.glassActive()) {
        m_quick->syncScheme();
        QApplication::setPalette(makePalette());
        m_quick->announceScheme();
    }

    // Fallback for windows the Create hook did not see (created before the
    // style, or reparented into a top-level), and the OpenGL opt-out that
    // needs the children: the buffer keeps its alpha, but the window paints opaque.
    makeTranslucent(window);
    if (window->property(kOwnTranslucent).toBool() && hostsOpenGl(window))
        dropTranslucent(window);
    syncWindowPalette(window);
}

// The application palette carries the Base tier for the app's glass state; a
// top-level whose buffer or tier differs (opaque window in a glass app,
// dialog = Thick, popup = opaque) overrides Window for itself.
void HyprnuxStyle::syncWindowPalette(QWidget *window)
{
    const Config &config = Config::instance();
    const QColor wanted = config.surface(windowTier(window), window->testAttribute(Qt::WA_TranslucentBackground));
    const QColor inherited = config.surface(Tier::Base, m_paletteGlass);
    if (wanted != inherited) {
        QPalette p;
        p.setColor(QPalette::Window, wanted);
        window->setPalette(p);
        window->setProperty(kOwnPalette, true);
    } else if (window->property(kOwnPalette).toBool()) {
        window->setPalette(QPalette());
        window->setProperty(kOwnPalette, QVariant());
    }
}

// A child that autofills with the (translucent) Window role would stack its
// alpha on its parent's; the parent already paints the same tint.
void HyprnuxStyle::polishChild(QWidget *widget)
{
#ifdef HX_HAVE_QUICK
    if (auto *quick = qobject_cast<QQuickWidget *>(widget))
        m_quick->polishQuickWidget(quick, isTranslucent(quick));
#endif
    if (!widget->autoFillBackground() || widget->backgroundRole() != QPalette::Window)
        return;
    const QBrush brush = widget->palette().brush(widget->backgroundRole());
    if (brush.style() != Qt::SolidPattern || brush.color().alpha() == 255)
        return;
    widget->setAutoFillBackground(false);
    widget->setProperty(kNoAutofill, true);
}

// Reduce motion, application side. QApplication's effects are process-wide and
// the app may have set them itself: they are remembered when we switch them off
// and put back as they were (never forced on) when reduceMotion goes away.
void HyprnuxStyle::applyMotion()
{
    static_assert(std::size(kMotionEffects) == std::size(decltype(m_effectsBefore){}));
    const bool reduce = Config::instance().values().reduceMotion;
    if (reduce == m_motionReduced)
        return;
    m_motionReduced = reduce;
    for (std::size_t i = 0; i < std::size(kMotionEffects); ++i) {
        if (reduce) {
            m_effectsBefore[i] = QApplication::isEffectEnabled(kMotionEffects[i]);
            QApplication::setEffectEnabled(kMotionEffects[i], false);
        } else {
            QApplication::setEffectEnabled(kMotionEffects[i], m_effectsBefore[i]);
        }
    }
}

void HyprnuxStyle::applyLive()
{
    if (m_applying || !qobject_cast<QApplication *>(QCoreApplication::instance()))
        return;
    applyMotion();
    m_quick->syncScheme();
    m_applying = true;
    const QPalette before = QApplication::palette();
    QApplication::setPalette(makePalette());
    followApplicationPalette(before, m_palette);
    const QList<QWidget *> widgets = QApplication::allWidgets();
    for (QWidget *w : widgets) {
        if (!w->testAttribute(Qt::WA_WState_Polished))
            continue;
        revertWidget(w);
        applyToWidget(w);
        w->update();
    }
    m_quick->refreshPopups();
    m_applying = false;
    m_quick->announceScheme();
}

// Top-level background: Source mode writes the tier's alpha straight into the
// buffer (a plain fill would stack on whatever is already there).
bool HyprnuxStyle::drawWindowBackground(const QStyleOption *option, QPainter *painter, const QWidget *widget) const
{
    if (!widget || !widget->isWindow() || !widget->testAttribute(Qt::WA_TranslucentBackground))
        return false;
    painter->save();
    painter->setCompositionMode(QPainter::CompositionMode_Source);
    painter->fillRect(option->rect, surface(windowTier(widget), true));
    painter->restore();
    return true;
}

// --- dispatch: families first, Breeze for the rest

void HyprnuxStyle::drawPrimitive(PrimitiveElement element, const QStyleOption *option, QPainter *painter,
                                 const QWidget *widget) const
{
    if (element == PE_Widget && drawWindowBackground(option, painter, widget))
        return;
    for (const Family *f : families())
        if (f->drawPrimitive(*this, element, option, painter, widget))
            return;
    QProxyStyle::drawPrimitive(element, option, painter, widget);
}

void HyprnuxStyle::drawControl(ControlElement element, const QStyleOption *option, QPainter *painter,
                               const QWidget *widget) const
{
    for (const Family *f : families())
        if (f->drawControl(*this, element, option, painter, widget))
            return;
    QProxyStyle::drawControl(element, option, painter, widget);
}

void HyprnuxStyle::drawComplexControl(ComplexControl control, const QStyleOptionComplex *option, QPainter *painter,
                                      const QWidget *widget) const
{
    for (const Family *f : families())
        if (f->drawComplexControl(*this, control, option, painter, widget))
            return;
    QProxyStyle::drawComplexControl(control, option, painter, widget);
}

int HyprnuxStyle::pixelMetric(PixelMetric metric, const QStyleOption *option, const QWidget *widget) const
{
    if (const auto r = askFamilies<int>([&](const Family &f) { return f.pixelMetric(*this, metric, option, widget); }))
        return *r;
    return QProxyStyle::pixelMetric(metric, option, widget);
}

QSize HyprnuxStyle::sizeFromContents(ContentsType type, const QStyleOption *option, const QSize &contentsSize,
                                     const QWidget *widget) const
{
    if (const auto r = askFamilies<QSize>(
            [&](const Family &f) { return f.sizeFromContents(*this, type, option, contentsSize, widget); }))
        return *r;
    return QProxyStyle::sizeFromContents(type, option, contentsSize, widget);
}

QRect HyprnuxStyle::subElementRect(SubElement element, const QStyleOption *option, const QWidget *widget) const
{
    if (const auto r = askFamilies<QRect>([&](const Family &f) { return f.subElementRect(*this, element, option, widget); }))
        return *r;
    return QProxyStyle::subElementRect(element, option, widget);
}

QRect HyprnuxStyle::subControlRect(ComplexControl control, const QStyleOptionComplex *option, SubControl subControl,
                                   const QWidget *widget) const
{
    if (const auto r = askFamilies<QRect>(
            [&](const Family &f) { return f.subControlRect(*this, control, option, subControl, widget); }))
        return *r;
    return QProxyStyle::subControlRect(control, option, subControl, widget);
}

QStyle::SubControl HyprnuxStyle::hitTestComplexControl(ComplexControl control, const QStyleOptionComplex *option,
                                                       const QPoint &pos, const QWidget *widget) const
{
    if (const auto r = askFamilies<SubControl>(
            [&](const Family &f) { return f.hitTestComplexControl(*this, control, option, pos, widget); }))
        return *r;
    return QProxyStyle::hitTestComplexControl(control, option, pos, widget);
}

int HyprnuxStyle::styleHint(StyleHint hint, const QStyleOption *option, const QWidget *widget,
                            QStyleHintReturn *returnData) const
{
    // Widget transitions instant. Busy indicators are not transitions and keep moving.
    if (Config::instance().values().reduceMotion && (hint == SH_Widget_Animation_Duration || hint == SH_Widget_Animate))
        return 0;
    if (const auto r = askFamilies<int>([&](const Family &f) { return f.styleHint(*this, hint, option, widget, returnData); }))
        return *r;
    return QProxyStyle::styleHint(hint, option, widget, returnData);
}

} // namespace hx
