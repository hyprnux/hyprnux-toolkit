// Offscreen loader that check() of the hyprnux-qt-style recipe compiles and
// runs (hyprnux-packages repository): the plugin must load and its key
// must be exactly "hyprnux", the name kdeglobals' widgetStyle= uses. Then the
// reduceMotion and glass values are driven through a values file in a throwaway
// XDG_STATE_HOME, with a throwaway XDG_RUNTIME_DIR for the Kirigami scheme
// (QTemporaryDir: TMPDIR decides where). Hermetic: no platform theme, no style
// override and a throwaway XDG_CONFIG_HOME, so the session's kdeglobals is never
// read (with widgetStyle=hyprnux the KDE platform theme would create a style of
// its own; a second instance is checked explicitly below).
// Arguments: tools/write-kdeglobals.py and src/defaults.json, for the parity of
// the Kirigami scheme with the KDE scheme desktop-sync writes (desktop-sync's
// theme-values vectors hold the Rust port to the same Python reference).
// Built for Qt 6 with HX_HAVE_QUICK (the Qt Quick glass checks), and for Qt 5
// without it, against the Qt 5 build of the style.
#include <QApplication>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFont>
#include <QImage>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMainWindow>
#include <QMap>
#include <QPainter>
#include <QFileSystemWatcher>
#include <QProcess>
#include <QProxyStyle>
#include <QPushButton>
#include <QSaveFile>
#include <QStringList>
#include <QStyle>
#include <QStyleFactory>
#include <QStyleOptionViewItem>
#include <QTemporaryDir>
#ifdef HX_HAVE_QUICK
#include <QQuickItem>
#include <QQuickWidget>
#include <QQuickWindow>
#endif
#include <cstdio>
#include <functional>
#include <memory>

namespace {

bool writeValues(const QString &dir, const QByteArray &json)
{
    QSaveFile f(dir + QStringLiteral("/hyprnux/qt-style.json"));
    if (!f.open(QIODevice::WriteOnly))
        return false;
    f.write(json + '\n');
    return f.commit();
}

#ifdef HX_HAVE_QUICK
QString schemePath()
{
    return qApp->property("KDE_COLOR_SCHEME_PATH").toString();
}

// The [Colors:<group>] BackgroundNormal line of a scheme file.
QByteArray background(const QString &path, const QByteArray &group)
{
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly))
        return {};
    bool in = false;
    for (const QByteArray &line : f.readAll().split('\n')) {
        if (line.startsWith('['))
            in = line == "[Colors:" + group + ']';
        else if (in && line.startsWith("BackgroundNormal="))
            return line.mid(17);
    }
    return {};
}

// A .colors / kdeglobals file as {group: {key: value}}, comments left out.
using Scheme = QMap<QByteArray, QMap<QByteArray, QByteArray>>;
Scheme readScheme(const QString &path)
{
    Scheme out;
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly))
        return out;
    QByteArray group;
    for (const QByteArray &line : f.readAll().split('\n')) {
        if (line.startsWith('[') && line.endsWith(']'))
            group = line.mid(1, line.size() - 2);
        else if (const qsizetype eq = line.indexOf('='); eq > 0 && !group.isEmpty())
            out[group][line.left(eq)] = line.mid(eq + 1);
    }
    return out;
}
#endif

#if QT_VERSION < QT_VERSION_CHECK(6, 0, 0)
// "#RRGGBBAA", the values file's color format.
QColor fileColor(const QString &text)
{
    bool ok = false;
    const uint v = text.mid(1).toUInt(&ok, 16);
    if (!ok || text.size() != 9)
        return {};
    return QColor(int((v >> 24) & 0xFF), int((v >> 16) & 0xFF), int((v >> 8) & 0xFF), int(v & 0xFF));
}
#endif

// The watcher is inotify driven: give the event loop a moment to deliver.
bool waitFor(const std::function<bool()> &condition)
{
    QElapsedTimer timer;
    timer.start();
    while (!condition()) {
        if (timer.elapsed() > 5000)
            return false;
        QCoreApplication::processEvents(QEventLoop::AllEvents, 50);
    }
    return true;
}

} // namespace

int main(int argc, char **argv)
{
    QTemporaryDir state;
    if (!state.isValid()) {
        std::fputs("cannot create a temporary state dir\n", stderr);
        return 3;
    }
    QDir(state.path()).mkpath(QStringLiteral("hyprnux"));
    qputenv("XDG_STATE_HOME", state.path().toUtf8());
    QTemporaryDir runtime;
    if (!runtime.isValid() || !QFile::setPermissions(runtime.path(), QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner)) {
        std::fputs("cannot create a temporary runtime dir\n", stderr);
        return 3;
    }
    qputenv("XDG_RUNTIME_DIR", runtime.path().toUtf8());
    QTemporaryDir config;
    if (!config.isValid()) {
        std::fputs("cannot create a temporary config dir\n", stderr);
        return 3;
    }
    qputenv("XDG_CONFIG_HOME", config.path().toUtf8());
    qunsetenv("QT_QPA_PLATFORMTHEME");
    qunsetenv("QT_STYLE_OVERRIDE");
    qunsetenv("QT_NO_SYNTHESIZED_BOLD");

    QApplication app(argc, argv);
#if QT_VERSION < QT_VERSION_CHECK(6, 0, 0)
    // Qt 5's offscreen platform defaults to a 12pt font, Qt 6's to 9pt: the
    // button heights below are checked with the same text size on both.
    {
        QFont font = QApplication::font();
        font.setPointSize(9);
        QApplication::setFont(font);
    }
#endif
    const QStringList keys = QStyleFactory::keys();
    if (!keys.contains(QStringLiteral("hyprnux"), Qt::CaseInsensitive)) {
        std::fprintf(stderr, "style keys: %s\n", qPrintable(keys.join(QLatin1Char(' '))));
        return 1;
    }
    QStyle *style = QStyleFactory::create(QStringLiteral("hyprnux"));
    if (!style) {
        std::fputs("QStyleFactory::create(\"hyprnux\") returned null\n", stderr);
        return 2;
    }
#if QT_VERSION >= QT_VERSION_CHECK(6, 1, 0)
    std::printf("ok: %s\n", qPrintable(style->name()));
#else
    std::printf("ok: %s\n", qPrintable(style->objectName())); // QStyle::name() is Qt 6.1+
#endif

    // Reduce motion: instant widget transitions, Qt UI effects off, then back.
    auto *proxy = qobject_cast<QProxyStyle *>(style);
    if (!proxy || !proxy->baseStyle()) {
        std::fputs("the hyprnux style is not a QProxyStyle over a base style\n", stderr);
        return 4;
    }
    const int baseDuration = proxy->baseStyle()->styleHint(QStyle::SH_Widget_Animation_Duration);
    // The app's own choice, which reduceMotion must give back.
    // (The offscreen platform has UI effects off: switch them on so that giving
    // them back is something the test can see.)
    QApplication::setEffectEnabled(Qt::UI_General, true);
    QApplication::setEffectEnabled(Qt::UI_AnimateMenu, true);
    const bool effectBefore = QApplication::isEffectEnabled(Qt::UI_AnimateMenu);
    if (!effectBefore) {
        std::fputs("cannot switch the UI effects on in this platform\n", stderr);
        return 4;
    }
    QApplication::setStyle(style); // the application owns it from here

    int rc = 0;
    auto check = [&rc](bool ok, const char *what) {
        std::printf("%s: %s\n", ok ? "ok" : "FAIL", what);
        if (!ok)
            rc = 5;
    };
    const auto duration = [&] { return style->styleHint(QStyle::SH_Widget_Animation_Duration); };

    check(qEnvironmentVariableIsSet("QT_NO_SYNTHESIZED_BOLD"), "Bold resolves to a real face, never a synthesized one");
    // hyprnux-ui's button_height and button_height_small.
    {
        QPushButton normal(QStringLiteral("Button"));
        QPushButton small(QStringLiteral("Button"));
        small.setProperty("hyprnux-size", "small");
        check(normal.sizeHint().height() == 36, "a push button is 36px tall");
        check(small.sizeHint().height() == 28, "a hyprnux-size=small push button is 28px tall");
    }
    check(duration() == baseDuration, "no values file: animation duration is the base style's");
    check(QApplication::isEffectEnabled(Qt::UI_AnimateMenu) == effectBefore, "no values file: UI effects untouched");

    if (!writeValues(state.path(), R"({"version":1,"reduceMotion":true})")) {
        std::fputs("cannot write the values file\n", stderr);
        return 3;
    }
    check(waitFor([&] { return duration() == 0; }), "reduceMotion true: animation duration is 0");
    check(style->styleHint(QStyle::SH_Widget_Animate) == 0, "reduceMotion true: SH_Widget_Animate is 0");
    for (const Qt::UIEffect effect : {Qt::UI_AnimateMenu, Qt::UI_FadeMenu, Qt::UI_AnimateCombo, Qt::UI_AnimateTooltip,
                                      Qt::UI_FadeTooltip, Qt::UI_AnimateToolBox})
        check(!QApplication::isEffectEnabled(effect), "reduceMotion true: a UI effect is off");

    if (!writeValues(state.path(), R"({"version":1,"reduceMotion":false})")) {
        std::fputs("cannot write the values file\n", stderr);
        return 3;
    }
    check(waitFor([&] { return duration() == baseDuration; }), "reduceMotion false: animation duration is the base style's");
    check(QApplication::isEffectEnabled(Qt::UI_AnimateMenu) == effectBefore, "reduceMotion false: UI effect is back to the app's choice");

    // secondaryButton "raised": a push button grows by its shadow's reach (2 + 8 / 2 = 6 with
    // the default raisedButton), the shadow paints in that margin, and "flat" gives 36 back.
    if (!writeValues(state.path(), R"({"version":1,"secondaryButton":"raised"})")) {
        std::fputs("cannot write the values file\n", stderr);
        return 3;
    }
    check(waitFor([&] { return QPushButton(QStringLiteral("Button")).sizeHint().height() == 42; }),
          "secondaryButton raised: a push button is 36px plus its 6px shadow margin");
    {
        QPushButton raised(QStringLiteral("Button"));
        raised.resize(raised.sizeHint());
        QImage img(raised.size(), QImage::Format_ARGB32_Premultiplied);
        img.fill(Qt::transparent);
        raised.render(&img);
        const int x = img.width() / 2;
        check(qAlpha(img.pixel(x, 18)) > 0 && qAlpha(img.pixel(x, 38)) > 0,
              "secondaryButton raised: the pill and its shadow below are painted");
    }
    if (!writeValues(state.path(), R"({"version":1,"secondaryButton":"flat"})")) {
        std::fputs("cannot write the values file\n", stderr);
        return 3;
    }
    check(waitFor([&] { return QPushButton(QStringLiteral("Button")).sizeHint().height() == 36; }),
          "secondaryButton flat: a push button is 36px again");

#if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
    // Qt 6 follows the platform color scheme, which repaints on a mode switch
    // by itself: `systemMode` changing alone must not reload the values (a
    // second repaint). The probe: a reload re-polishes every widget, which
    // switches a translucent child's autofill back off.
    {
        if (!writeValues(state.path(), R"({"version":1,"secondaryButton":"raised","systemMode":"dark"})")) {
            std::fputs("cannot write the values file\n", stderr);
            return 3;
        }
        check(waitFor([&] { return QPushButton(QStringLiteral("Button")).sizeHint().height() == 42; }),
              "systemMode: the values file with systemMode dark is read");
        QWidget top;
        auto *child = new QWidget(&top);
        child->setAutoFillBackground(true);
        top.ensurePolished();
        check(!child->autoFillBackground(), "probe: the style turns a translucent child's autofill off");
        child->setAutoFillBackground(true);

        QFileSystemWatcher seen(QStringList{state.path() + QStringLiteral("/hyprnux")});
        bool delivered = false;
        QObject::connect(&seen, &QFileSystemWatcher::directoryChanged, [&delivered] { delivered = true; });
        if (!writeValues(state.path(), R"({"version":1,"secondaryButton":"raised","systemMode":"light"})")) {
            std::fputs("cannot write the values file\n", stderr);
            return 3;
        }
        check(waitFor([&] { return delivered; }), "systemMode: the rewrite reached the event loop");
        QCoreApplication::processEvents(QEventLoop::AllEvents, 100);
        check(child->autoFillBackground(), "systemMode alone changed: no reload on Qt 6");

        if (!writeValues(state.path(), R"({"version":1,"secondaryButton":"flat","systemMode":"light"})")) {
            std::fputs("cannot write the values file\n", stderr);
            return 3;
        }
        check(waitFor([&] { return QPushButton(QStringLiteral("Button")).sizeHint().height() == 36; }),
              "systemMode: another key changed reloads");
        check(!child->autoFillBackground(), "probe: that reload re-polished the child");
    }
#else
    // Qt 5 has no platform color scheme: the mode is the file's `systemMode`,
    // dark when the key is missing, and the `mode` pin beats it.
    {
        QFile defaults(QCoreApplication::arguments().value(2));
        if (!defaults.open(QIODevice::ReadOnly)) {
            std::fputs("usage: check-style <write-kdeglobals.py> <defaults.json>\n", stderr);
            return 3;
        }
        const QJsonObject colors = QJsonDocument::fromJson(defaults.readAll()).object().value(QStringLiteral("colors")).toObject();
        const auto text = [&](const char *mode) {
            return fileColor(colors.value(QLatin1String(mode)).toObject().value(QStringLiteral("textPrimary")).toString());
        };
        const QColor darkText = text("dark");
        const QColor lightText = text("light");
        if (!darkText.isValid() || !lightText.isValid() || darkText == lightText) {
            std::fputs("defaults.json has no distinct dark and light textPrimary\n", stderr);
            return 3;
        }
        const auto windowText = [] { return QApplication::palette().color(QPalette::Active, QPalette::WindowText); };
        check(windowText() == darkText, "Qt 5, no systemMode: dark");

        const struct {
            const char *json;
            const QColor &want;
            const char *what;
        } steps[] = {
            {R"({"version":1,"systemMode":"light"})", lightText, "Qt 5, systemMode light: the palette is light"},
            {R"({"version":1,"systemMode":"dark"})", darkText, "Qt 5, systemMode dark: the palette is dark"},
            {R"({"version":1,"systemMode":"light"})", lightText, "Qt 5, systemMode light again: light"},
            {R"({"version":1})", darkText, "Qt 5, systemMode missing: dark"},
            {R"({"version":1,"mode":"light","systemMode":"dark"})", lightText, "Qt 5, mode light pinned: beats systemMode dark"},
            {R"({"version":1,"mode":"dark","systemMode":"light"})", darkText, "Qt 5, mode dark pinned: beats systemMode light"},
            {R"({"version":1,"systemMode":"light"})", lightText, "Qt 5, pin gone: systemMode light rules"},
        };
        for (const auto &step : steps) {
            if (!writeValues(state.path(), step.json)) {
                std::fputs("cannot write the values file\n", stderr);
                return 3;
            }
            check(waitFor([&] { return windowText() == step.want; }), step.what);
        }
        if (!writeValues(state.path(), R"({"version":1})")) {
            std::fputs("cannot write the values file\n", stderr);
            return 3;
        }
        check(waitFor([&] { return windowText() == darkText; }), "Qt 5: back to the defaults");
    }
#endif

#ifdef HX_HAVE_QUICK
    // Glass for Qt Quick content (src/quick.h).
    const QString glassScheme = schemePath();
    check(!glassScheme.isEmpty() && glassScheme.startsWith(runtime.path()), "glass: Kirigami points at our scheme");
    check(background(glassScheme, "View").count(',') == 3, "glass: View background carries an alpha");
    check(background(glassScheme, "Button").count(',') == 2, "glass: Button background stays opaque");

    // Another instance of the style (the platform theme's, say) shares the
    // scheme: it takes ours for ours, and its going away leaves it set.
    {
        std::unique_ptr<QStyle> second(QStyleFactory::create(QStringLiteral("hyprnux")));
        check(second && schemePath() == glassScheme, "second style: our scheme is kept");
    }
    check(schemePath() == glassScheme, "second style gone: our scheme is still set");
#endif

    // A window the style made translucent gets its background back when the
    // style lets it go (Qt leaves WA_NoSystemBackground behind).
    {
        QWidget top;
        const bool translucent = top.testAttribute(Qt::WA_TranslucentBackground);
        style->unpolish(&top);
        check(translucent && !top.testAttribute(Qt::WA_TranslucentBackground)
                  && !top.testAttribute(Qt::WA_NoSystemBackground),
              "released window: no translucency, and its background painted again");
    }

    // Selection pill: a Qt Quick delegate draws its selected text for a solid
    // fill, an item view gets the translucent accent container.
    {
        const auto selectedPill = [&](QObject *styleObject) {
            QImage image(120, 32, QImage::Format_ARGB32_Premultiplied);
            image.fill(Qt::transparent);
            QStyleOptionViewItem opt;
            opt.rect = image.rect();
            opt.state = QStyle::State_Enabled | QStyle::State_Active | QStyle::State_Selected;
            opt.viewItemPosition = QStyleOptionViewItem::OnlyOne;
            opt.styleObject = styleObject;
            QPainter painter(&image);
            style->drawPrimitive(QStyle::PE_PanelItemViewItem, &opt, &painter, nullptr);
            painter.end();
            return image.pixelColor(60, 16);
        };
#ifdef HX_HAVE_QUICK
        QQuickItem item;
        check(selectedPill(&item).alpha() == 255, "Qt Quick selection: a solid pill");
#endif
        const QColor container = selectedPill(nullptr);
        check(container.alpha() > 0 && container.alpha() < 255, "item view selection: the translucent accent pill");
    }

#ifdef HX_HAVE_QUICK
    // The Kirigami scheme is the KDE scheme desktop-sync writes (the Python
    // reference here), but for the glass: the Window, View and Header fills keep
    // their tint's alpha (their alternates are composited over it), and the Button
    // and Complementary fills are the palette's opaque ones.
    {
        const QStringList args = QCoreApplication::arguments();
        QFile defaults(args.value(2));
        QTemporaryDir reference;
        if (args.size() < 3 || !defaults.open(QIODevice::ReadOnly) || !reference.isValid()) {
            std::fputs("usage: check-style <write-kdeglobals.py> <defaults.json>\n", stderr);
            return 3;
        }
        QJsonObject values = QJsonDocument::fromJson(defaults.readAll()).object();
        const QString valuesPath = reference.path() + QStringLiteral("/values.json");
        for (const char *mode : {"dark", "light"}) {
            values[QStringLiteral("mode")] = QString::fromLatin1(mode);
            const QByteArray json = QJsonDocument(values).toJson(QJsonDocument::Compact);
            QSaveFile f(valuesPath);
            if (!f.open(QIODevice::WriteOnly) || f.write(json) != json.size() || !f.commit()
                || !writeValues(state.path(), json)) {
                std::fputs("cannot write the values file\n", stderr);
                return 3;
            }
            const QString config = reference.path() + QStringLiteral("/config-") + QLatin1String(mode);
            const int exit = QProcess::execute(QStringLiteral("python3"),
                                               {args.value(1), valuesPath, config,
                                                QStringLiteral("--") + QLatin1String(mode)});
            const Scheme expected = readScheme(config + QStringLiteral("/kdeglobals"));
            check(exit == 0 && expected.contains("Colors:Window"), "parity: the Python reference wrote kdeglobals");
            const auto rgb = [](const QByteArray &v) { return v.split(',').mid(0, 3); };
            // The reload shows in the scheme Kirigami reads: this mode's text and
            // window fill.
            const QMap<QByteArray, QByteArray> window = expected.value("Colors:Window");
            check(waitFor([&] {
                      const QMap<QByteArray, QByteArray> now = readScheme(schemePath()).value("Colors:Window");
                      return now.value("ForegroundNormal") == window.value("ForegroundNormal")
                          && rgb(now.value("BackgroundNormal")) == rgb(window.value("BackgroundNormal"));
                  }),
                  "parity: the Kirigami scheme follows the mode");
            const Scheme ours = readScheme(schemePath());
            bool same = true;
            for (auto group = expected.cbegin(); group != expected.cend(); ++group) {
                if (!group.key().startsWith("Colors:") && !group.key().startsWith("ColorEffects:") && group.key() != "WM")
                    continue; // [General] and [KDE]: kdeglobals only
                const bool tinted = group.key() == "Colors:Window" || group.key() == "Colors:View"
                    || group.key().startsWith("Colors:Header");
                const bool opaqueFill = group.key() == "Colors:Button" || group.key() == "Colors:Complementary";
                const QMap<QByteArray, QByteArray> mine = ours.value(group.key());
                if (mine.keys() != group->keys()) {
                    std::fprintf(stderr, "  %s %s: keys differ\n", mode, group.key().constData());
                    same = false;
                    continue;
                }
                for (auto entry = group->cbegin(); entry != group->cend(); ++entry) {
                    const QByteArray &key = entry.key();
                    const bool background = key.startsWith("Background");
                    if (background && (opaqueFill || (tinted && key == "BackgroundAlternate")))
                        continue;
                    const bool match = background && tinted ? rgb(mine.value(key)) == rgb(entry.value())
                                                            : mine.value(key) == entry.value();
                    if (!match) {
                        std::fprintf(stderr, "  %s [%s] %s: %s, reference %s\n", mode, group.key().constData(),
                                     key.constData(), mine.value(key).constData(), entry.value().constData());
                        same = false;
                    }
                }
            }
            check(same, "parity: the Kirigami scheme is desktop-sync's KDE scheme but for the glass fills");
        }
    }

    QMainWindow window;
    auto *quick = new QQuickWidget(&window);
    window.setCentralWidget(quick);
    window.show();
    check(window.testAttribute(Qt::WA_TranslucentBackground), "glass: a window hosting a QQuickWidget is translucent");
    check(quick->quickWindow()->color() == QColor(Qt::transparent), "glass: the QQuickWidget scene clears to transparent");

    if (!writeValues(state.path(), R"({"version":1,"glass":false})")) {
        std::fputs("cannot write the values file\n", stderr);
        return 3;
    }
    check(waitFor([&] { return schemePath().isEmpty(); }), "glass off: Kirigami gets its own scheme back");

    // A scheme the application chose itself (KColorSchemeManager) is kept.
    qApp->setProperty("KDE_COLOR_SCHEME_PATH", QStringLiteral("/nonexistent/app-choice.colors"));
    if (!writeValues(state.path(), R"({"version":1,"glass":true})")) {
        std::fputs("cannot write the values file\n", stderr);
        return 3;
    }
    // The reload shows in the palette: the window role is translucent again.
    check(waitFor([&] { return QApplication::palette().color(QPalette::Window).alpha() != 255; }),
          "glass on: the palette is translucent again");
    check(schemePath() == QStringLiteral("/nonexistent/app-choice.colors"), "glass on: the app's own scheme is kept");
#else
    // No Qt Quick: glass off and on shows in the palette alone.
    if (!writeValues(state.path(), R"({"version":1,"glass":false})")) {
        std::fputs("cannot write the values file\n", stderr);
        return 3;
    }
    check(waitFor([&] { return QApplication::palette().color(QPalette::Window).alpha() == 255; }),
          "glass off: the palette is opaque");
    if (!writeValues(state.path(), R"({"version":1,"glass":true})")) {
        std::fputs("cannot write the values file\n", stderr);
        return 3;
    }
    check(waitFor([&] { return QApplication::palette().color(QPalette::Window).alpha() != 255; }),
          "glass on: the palette is translucent again");
#endif

    // VLC stays opaque with glass on and an empty exceptions list: its video
    // output is a native surface the desktop would show through.
    {
        const QString name = QCoreApplication::applicationName();
        QCoreApplication::setApplicationName(QStringLiteral("vlc"));
        {
            QWidget vlc;
            check(!vlc.testAttribute(Qt::WA_TranslucentBackground), "VLC: a top-level stays opaque");
        }
        QCoreApplication::setApplicationName(name);
        QWidget other;
        check(other.testAttribute(Qt::WA_TranslucentBackground), "VLC: another app's top-level still gets glass");
    }
    return rc;
}
