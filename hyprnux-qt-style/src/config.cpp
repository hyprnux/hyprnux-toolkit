#include "config.h"

#include "paint.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonParseError>
#include <QMetaObject>
#include <QSet>
#include <QStandardPaths>
#include <QStyleHints>

#include <algorithm>

namespace hx {

namespace {

struct ColorField {
    const char *key;
    QColor ModeColors::*member;
};

const ColorField kFields[] = {
    {"accent", &ModeColors::accent},
    {"accentStrong", &ModeColors::accentStrong},
    {"accentGlyphFill", &ModeColors::accentGlyphFill},
    {"accentContainer", &ModeColors::accentContainer},
    {"onAccent", &ModeColors::onAccent},
    {"textPrimary", &ModeColors::textPrimary},
    {"textSecondary", &ModeColors::textSecondary},
    {"textTertiary", &ModeColors::textTertiary},
    {"textDisabled", &ModeColors::textDisabled},
    {"borderSubtle", &ModeColors::borderSubtle},
    {"borderEmphasis", &ModeColors::borderEmphasis},
    {"borderFocus", &ModeColors::borderFocus},
    {"hover", &ModeColors::hover},
    {"pressed", &ModeColors::pressed},
    {"toggleOff", &ModeColors::toggleOff},
    {"success", &ModeColors::success},
    {"warning", &ModeColors::warning},
    {"danger", &ModeColors::danger},
    {"surfaceBase", &ModeColors::surfaceBase},
    {"surfaceThin", &ModeColors::surfaceThin},
    {"surfaceRegular", &ModeColors::surfaceRegular},
    {"surfaceThick", &ModeColors::surfaceThick},
    {"surfacePopup", &ModeColors::surfacePopup},
    {"chromeClose", &ModeColors::chromeClose},
    {"chromeFloat", &ModeColors::chromeFloat},
    {"chromeFullscreen", &ModeColors::chromeFullscreen},
    {"chromeIdle", &ModeColors::chromeIdle},
};

// "#RRGGBBAA" or "#RRGGBB". QColor::fromString reads 8 digits as #AARRGGBB, so
// the file format is parsed by hand.
QColor parseColor(const QString &text)
{
    if (!text.startsWith(QLatin1Char('#')) || (text.size() != 7 && text.size() != 9))
        return {};
    bool ok = false;
    const uint value = QStringView(text).mid(1).toUInt(&ok, 16);
    if (!ok)
        return {};
    if (text.size() == 7)
        return QColor::fromRgb(int((value >> 16) & 0xFF), int((value >> 8) & 0xFF), int(value & 0xFF));
    return QColor::fromRgb(int((value >> 24) & 0xFF), int((value >> 16) & 0xFF),
                           int((value >> 8) & 0xFF), int(value & 0xFF));
}

QJsonObject mergeObjects(const QJsonObject &base, const QJsonObject &over)
{
    QJsonObject out = base;
    for (auto it = over.begin(); it != over.end(); ++it) {
        if (it.value().isObject() && out.value(it.key()).isObject())
            out.insert(it.key(), mergeObjects(out.value(it.key()).toObject(), it.value().toObject()));
        else
            out.insert(it.key(), it.value());
    }
    return out;
}

void readModeColors(const QJsonObject &obj, const QString &where, ModeColors &out, QStringList &problems)
{
    for (const ColorField &f : kFields) {
        const QJsonValue v = obj.value(QLatin1String(f.key));
        const QColor c = v.isString() ? parseColor(v.toString()) : QColor();
        if (c.isValid())
            out.*f.member = c;
        else if (!v.isUndefined())
            problems << QStringLiteral("%1.%2 is not a #RRGGBBAA color").arg(where, QLatin1String(f.key));
    }
    // A file written before accentGlyphFill existed: it follows that file's accentStrong.
    if (!obj.contains(QLatin1String("accentGlyphFill")) && obj.contains(QLatin1String("accentStrong")))
        out.accentGlyphFill = out.accentStrong;
}

void readRaised(const QJsonObject &obj, const QString &where, RaisedButton &out, QStringList &problems)
{
    const struct { const char *key; QColor RaisedButton::*member; } colors[] = {
        {"fill", &RaisedButton::fill}, {"fillHover", &RaisedButton::fillHover},
        {"fillPressed", &RaisedButton::fillPressed}, {"fillDisabled", &RaisedButton::fillDisabled},
        {"edge", &RaisedButton::edge}, {"shadow", &RaisedButton::shadow},
        {"shadowPressed", &RaisedButton::shadowPressed}};
    for (const auto &f : colors) {
        const QJsonValue v = obj.value(QLatin1String(f.key));
        const QColor c = v.isString() ? parseColor(v.toString()) : QColor();
        if (c.isValid())
            out.*f.member = c;
        else if (!v.isUndefined())
            problems << QStringLiteral("%1.%2 is not a #RRGGBBAA color").arg(where, QLatin1String(f.key));
    }
    const struct { const char *key; qreal RaisedButton::*member; } lengths[] = {
        {"shadowOffsetY", &RaisedButton::shadowOffsetY},
        {"shadowOffsetYPressed", &RaisedButton::shadowOffsetYPressed},
        {"shadowBlur", &RaisedButton::shadowBlur}};
    for (const auto &f : lengths) {
        const QJsonValue v = obj.value(QLatin1String(f.key));
        if (v.isDouble())
            out.*f.member = std::clamp(v.toDouble(), 0.0, 16.0);
        else if (!v.isUndefined())
            problems << QStringLiteral("%1.%2 is not a number").arg(where, QLatin1String(f.key));
    }
}

// Reads `obj` over `out` (which already holds the fallback); a bad key keeps
// the fallback for that key and is reported.
void readValues(const QJsonObject &obj, Values &out, QStringList &problems)
{
    if (obj.contains(QLatin1String("glass"))) {
        if (obj.value(QLatin1String("glass")).isBool())
            out.glass = obj.value(QLatin1String("glass")).toBool();
        else
            problems << QStringLiteral("glass is not a boolean");
    }

    if (obj.contains(QLatin1String("reduceMotion"))) {
        if (obj.value(QLatin1String("reduceMotion")).isBool())
            out.reduceMotion = obj.value(QLatin1String("reduceMotion")).toBool();
        else
            problems << QStringLiteral("reduceMotion is not a boolean");
    }

    const QJsonValue secondary = obj.value(QLatin1String("secondaryButton"));
    if (secondary.toString() == QLatin1String("raised"))
        out.secondaryRaised = true;
    else if (secondary.toString() == QLatin1String("flat"))
        out.secondaryRaised = false;
    else if (!secondary.isUndefined())
        problems << QStringLiteral("secondaryButton must be \"flat\" or \"raised\"");

    const QJsonValue mode = obj.value(QLatin1String("mode"));
    if (mode.isNull() || mode.isUndefined()) {
        out.mode = ModePin::Auto;
    } else if (mode.toString() == QLatin1String("dark")) {
        out.mode = ModePin::Dark;
    } else if (mode.toString() == QLatin1String("light")) {
        out.mode = ModePin::Light;
    } else {
        problems << QStringLiteral("mode must be null, \"dark\" or \"light\"");
    }

    // Not the `mode` pin: the desktop's own mode, which the pin overrides.
    const QJsonValue systemMode = obj.value(QLatin1String("systemMode"));
    if (systemMode.isUndefined() || systemMode.isNull()) {
        out.systemDark = true;
    } else if (systemMode.toString() == QLatin1String("dark")) {
        out.systemDark = true;
    } else if (systemMode.toString() == QLatin1String("light")) {
        out.systemDark = false;
    } else {
        problems << QStringLiteral("systemMode must be \"dark\" or \"light\"");
    }

    if (obj.value(QLatin1String("exceptions")).isArray()) {
        out.exceptions.clear();
        for (const QJsonValue &e : obj.value(QLatin1String("exceptions")).toArray())
            if (e.isString() && !e.toString().trimmed().isEmpty())
                out.exceptions << e.toString().trimmed().toLower();
    } else if (obj.contains(QLatin1String("exceptions"))) {
        problems << QStringLiteral("exceptions is not an array");
    }

    const QJsonObject radii = obj.value(QLatin1String("radii")).toObject();
    const struct { const char *key; int Values::*member; } radiusFields[] = {
        {"small", &Values::radiusSmall}, {"medium", &Values::radiusMedium}, {"large", &Values::radiusLarge}};
    for (const auto &f : radiusFields) {
        const QJsonValue v = radii.value(QLatin1String(f.key));
        if (v.isDouble())
            out.*f.member = std::clamp(int(v.toDouble() + 0.5), 0, 64);
        else if (!v.isUndefined())
            problems << QStringLiteral("radii.%1 is not a number").arg(QLatin1String(f.key));
    }

    const QJsonObject colors = obj.value(QLatin1String("colors")).toObject();
    readModeColors(colors.value(QLatin1String("dark")).toObject(), QStringLiteral("colors.dark"), out.dark, problems);
    readModeColors(colors.value(QLatin1String("light")).toObject(), QStringLiteral("colors.light"), out.light, problems);

    const QJsonObject raised = obj.value(QLatin1String("raisedButton")).toObject();
    readRaised(raised.value(QLatin1String("dark")).toObject(), QStringLiteral("raisedButton.dark"), out.raisedDark, problems);
    readRaised(raised.value(QLatin1String("light")).toObject(), QStringLiteral("raisedButton.light"), out.raisedLight, problems);
}

const QString kKeepLast = QStringLiteral("(keeping the last good values)");

} // namespace

struct Config::Defaults {
    QJsonObject json;
    Values values;
};

Config &Config::instance()
{
    static Config *inst = new Config(QCoreApplication::instance());
    return *inst;
}

Config::Config(QObject *parent)
    : QObject(parent)
    , m_defaults(new Defaults)
{
    QFile qrc(QStringLiteral(":/hyprnux/defaults.json"));
    QStringList problems;
    if (qrc.open(QIODevice::ReadOnly)) {
        m_defaults->json = QJsonDocument::fromJson(qrc.readAll()).object();
        readValues(m_defaults->json, m_defaults->values, problems);
    } else {
        problems << QStringLiteral("built-in defaults are missing");
    }
    if (!problems.isEmpty())
        qWarning().noquote() << "hyprnux-qt-style: built-in defaults:" << problems.join(QStringLiteral("; "));
    m_values = m_defaults->values;

    QString state = qEnvironmentVariable("XDG_STATE_HOME");
    if (state.isEmpty())
        state = QDir::homePath() + QStringLiteral("/.local/state");
    m_path = QDir::cleanPath(state + QStringLiteral("/hyprnux/qt-style.json"));

    // inotify only (no polling): the file, and its directory so that an atomic
    // rename over the file, or the file appearing later, is seen.
    m_watcher = new QFileSystemWatcher(this);
    connect(m_watcher, &QFileSystemWatcher::fileChanged, this, [this] { reload(); });
    connect(m_watcher, &QFileSystemWatcher::directoryChanged, this, [this] { reload(); });

#if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
    if (auto *hints = QGuiApplication::styleHints()) {
        connect(hints, &QStyleHints::colorSchemeChanged, this, [this] {
            if (m_values.mode == ModePin::Auto) {
                // Queued: let Qt finish resetting its own palette first.
                QMetaObject::invokeMethod(this, &Config::changed, Qt::QueuedConnection);
            }
        });
    }
#endif

    reload();
}

void Config::rewatch()
{
    const QFileInfo file(m_path);
    // Watch the deepest directory that exists so that creating the missing
    // ones is also noticed.
    QString dir = file.absolutePath();
    while (!QFileInfo::exists(dir)) {
        const QString parent = QFileInfo(dir).absolutePath();
        if (parent == dir)
            break;
        dir = parent;
    }

    QSet<QString> wanted;
    wanted.insert(dir);
    if (file.exists())
        wanted.insert(m_path);

    QSet<QString> current;
    for (const QString &p : m_watcher->files())
        current.insert(p);
    for (const QString &p : m_watcher->directories())
        current.insert(p);

    const QStringList drop = QList<QString>(current.constBegin(), current.constEnd());
    for (const QString &p : drop)
        if (!wanted.contains(p))
            m_watcher->removePath(p);
    for (const QString &p : std::as_const(wanted))
        if (!current.contains(p))
            m_watcher->addPath(p);
}

void Config::warnOnce(const QString &message, const QString &outcome)
{
    if (message == m_lastWarning)
        return;
    m_lastWarning = message;
    qWarning().noquote() << "hyprnux-qt-style:" << m_path << ":" << message << outcome;
}

void Config::reload()
{
    rewatch(); // after an atomic rename the old inode's watch is gone

    Values next = m_defaults->values;
    QJsonObject merged = m_defaults->json;

    QFile f(m_path);
    if (f.exists()) {
        if (!f.open(QIODevice::ReadOnly)) {
            warnOnce(QStringLiteral("cannot be read: %1").arg(f.errorString()), kKeepLast);
            return;
        }
        QJsonParseError err;
        const QJsonDocument doc = QJsonDocument::fromJson(f.readAll(), &err);
        if (err.error != QJsonParseError::NoError || !doc.isObject()) {
            warnOnce(err.error != QJsonParseError::NoError ? err.errorString()
                                                          : QStringLiteral("top level is not an object"),
                     kKeepLast);
            return;
        }
        merged = mergeObjects(m_defaults->json, doc.object());
    }

    QStringList problems;
    readValues(merged, next, problems);
    if (problems.isEmpty())
        m_lastWarning.clear();
    else
        warnOnce(problems.join(QStringLiteral("; ")), QStringLiteral("(those keys keep their defaults)"));

#if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
    // Qt 6 follows the color scheme, which already repaints on a mode switch:
    // `systemMode` changing alone must not repaint a second time.
    merged.remove(QLatin1String("systemMode"));
#endif
    const QByteArray fingerprint = QJsonDocument(merged).toJson(QJsonDocument::Compact);
    if (fingerprint == m_fingerprint)
        return;
    m_fingerprint = fingerprint;
    m_values = next;
    Q_EMIT changed();
}

bool Config::isDark() const
{
    switch (m_values.mode) {
    case ModePin::Dark:
        return true;
    case ModePin::Light:
        return false;
    case ModePin::Auto:
        break;
    }
#if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
    if (const auto *hints = QGuiApplication::styleHints())
        return hints->colorScheme() != Qt::ColorScheme::Light;
    return true;
#else
    return m_values.systemDark;
#endif
}

bool Config::isException() const
{
    // Opaque whatever the values say: VLC's video output is a native surface
    // that a translucent window shows the desktop through. Checked before the
    // configured list, which may be empty.
    static const QStringList builtIn = {QStringLiteral("vlc")};
    QStringList ids;
    ids << QCoreApplication::applicationName().toLower();
    ids << QGuiApplication::desktopFileName().toLower();
    if (ids.last().endsWith(QLatin1String(".desktop")))
        ids << ids.last().chopped(8);
    const QStringList args = QCoreApplication::arguments();
    if (!args.isEmpty())
        ids << QFileInfo(args.first()).fileName().toLower();
    return std::any_of(ids.cbegin(), ids.cend(), [this](const QString &id) {
        return !id.isEmpty() && (builtIn.contains(id) || m_values.exceptions.contains(id));
    });
}

int Config::radius(Radius r) const
{
    switch (r) {
    case Radius::None:
        return 0;
    case Radius::Small:
        return m_values.radiusSmall;
    case Radius::Medium:
        return m_values.radiusMedium;
    case Radius::Large:
        return m_values.radiusLarge;
    case Radius::Pill:
        return 999;
    }
    return 0;
}

QColor Config::surface(Tier tier, bool translucent) const
{
    const ModeColors &c = colors();
    QColor tint;
    switch (tier) {
    case Tier::Base:
        tint = c.surfaceBase;
        break;
    case Tier::Thin:
        tint = c.surfaceThin;
        break;
    case Tier::Regular:
        tint = c.surfaceRegular;
        break;
    case Tier::Thick:
        tint = c.surfaceThick;
        break;
    case Tier::Popup:
        return c.surfacePopup;
    }
    if (translucent)
        return tint;

    // No glass behind an opaque buffer: flatten over the popup color and let the
    // lighter tiers differ from the window by one overlay step.
    QColor flat = paint::over(tint, c.surfacePopup);
    if (tier == Tier::Thin || tier == Tier::Regular)
        flat = paint::over(c.hover, flat);
    flat.setAlpha(255);
    return flat;
}

} // namespace hx
