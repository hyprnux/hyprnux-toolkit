// Values model of the style: built-in defaults (qrc) overridden by
// $XDG_STATE_HOME/hyprnux/qt-style.json, watched with inotify.
// Shape and semantics: docs/third-party-theming.md, "What is the values file?".
// Colors in the file are "#RRGGBBAA".
#pragma once

#include <QByteArray>
#include <QColor>
#include <QObject>
#include <QString>
#include <QStringList>

class QFileSystemWatcher;

namespace hx {

// Material tiers of the elevation model (spec, "How are surfaces layered?").
// Popup is opaque.
enum class Tier { Base, Thin, Regular, Thick, Popup };

enum class Radius { None, Small, Medium, Large, Pill };

struct ModeColors {
    QColor accent, accentStrong, accentGlyphFill, accentContainer, onAccent;
    QColor textPrimary, textSecondary, textTertiary, textDisabled;
    QColor borderSubtle, borderEmphasis, borderFocus;
    QColor hover, pressed, toggleOff;
    QColor success, warning, danger;
    QColor surfaceBase, surfaceThin, surfaceRegular, surfaceThick, surfacePopup;
    QColor chromeClose, chromeFloat, chromeFullscreen, chromeIdle;
};

// The raised secondary button of one mode (the contract's `raisedButton`): a pill of
// its own fill per state and a 1px edge over a black drop shadow, lengths in px.
struct RaisedButton {
    QColor fill, fillHover, fillPressed, fillDisabled, edge, shadow, shadowPressed;
    qreal shadowOffsetY = 2, shadowOffsetYPressed = 1, shadowBlur = 8;
};

enum class ModePin { Auto, Dark, Light };

struct Values {
    bool glass = true;
    bool reduceMotion = false; // widget transitions instant, Qt UI effects off
    bool secondaryRaised = false; // `secondaryButton` "raised": push buttons are raised pills
    ModePin mode = ModePin::Auto;
    // `systemMode`: the desktop's resolved mode as desktop-sync last wrote it
    // (a missing key counts as dark). Only the Qt 5 build reads it.
    bool systemDark = true;
    QStringList exceptions; // lower-case app ids
    int radiusSmall = 8;
    int radiusMedium = 12;
    int radiusLarge = 16;
    ModeColors dark;
    ModeColors light;
    RaisedButton raisedDark;
    RaisedButton raisedLight;
};

class Config : public QObject {
    Q_OBJECT
public:
    // Parented to the application; needs a QCoreApplication to exist.
    static Config &instance();

    const Values &values() const { return m_values; }
    QString filePath() const { return m_path; }

    // Resolved dark/light: the `mode` pin, else the platform color scheme on
    // Qt 6 (Unknown counts as dark, Hyprnux's default), else `systemMode` on
    // Qt 5, which has no color scheme to ask.
    bool isDark() const;
    const ModeColors &colors() const { return isDark() ? m_values.dark : m_values.light; }
    const RaisedButton &raised() const { return isDark() ? m_values.raisedDark : m_values.raisedLight; }

    // Whether this application matches a built-in opaque app (VLC: glass
    // behind its video surface shows through) or an entry of `exceptions`
    // (application name, desktop file name or argv[0] basename, compared
    // lower-case). Evaluated on demand: the name is usually set after the
    // style exists.
    bool isException() const;
    // Glass is on and this app is not excepted: top-levels get translucent.
    bool glassActive() const { return m_values.glass && !isException(); }

    int radius(Radius r) const;

    // Fill color of a tier. `translucent` false means the surface sits on an
    // opaque buffer (no compositor glass behind it), so the tint is flattened:
    // the tier's density is then expressed with the hover overlay instead.
    QColor surface(Tier tier, bool translucent = true) const;

    // Re-read the file now (also runs from the watcher).
    void reload();

Q_SIGNALS:
    // Values or resolved mode changed; connect to rebuild palette and repaint.
    void changed();

private:
    explicit Config(QObject *parent);
    void rewatch();
    void warnOnce(const QString &message, const QString &outcome);

    QString m_path;
    QFileSystemWatcher *m_watcher = nullptr;
    Values m_values;
    QByteArray m_fingerprint;
    QString m_lastWarning;
    struct Defaults;
    Defaults *m_defaults = nullptr;
};

} // namespace hx
