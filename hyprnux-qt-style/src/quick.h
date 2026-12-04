// Glass for Qt Quick content: Kirigami pages hosted in a QQuickWidget (System
// Settings, KCMs) and Kirigami windows.
//
// Kirigami does not paint with the QPalette: its colors come from KColorScheme,
// that is kdeglobals, whose colors are opaque. For a glass application the style
// points Kirigami at a color scheme of its own (the app property
// KDE_COLOR_SCHEME_PATH, which KColorScheme reads for every scheme it builds)
// whose Window, View and Header backgrounds are the tier tints, alpha included,
// written from the same values as the palette. Text colors match the palette.
//
// Two things that trick needs around it:
// - A QQuickWidget clears its scene to an opaque color; in a translucent window
//   it is cleared to transparent instead (in an opaque one, to the flattened
//   window color, so the tints never land on the default white).
// - A Qt Quick window clears with its color unpremultiplied: a translucent
//   Kirigami window color is given premultiplied.
// - Qt Quick popups (menus, combo lists, dialogs, sheets) are items drawn over
//   the page and fill with the same Kirigami background: their background is
//   set to the opaque popup color, as the widget menus are. A non-modal drawer
//   is a docked sidebar, not a popup, and keeps the tint.
#pragma once

#include <QList>
#include <QObject>
#include <QPointer>
#include <QString>

class QEvent;
class QQuickItem;
class QQuickWidget;
class QQuickWindow;
class QWidget;

namespace hx {

class QuickGlass : public QObject {
    Q_OBJECT
public:
    explicit QuickGlass(QObject *parent = nullptr);
    ~QuickGlass() override;

    // Point Kirigami at the glass color scheme, or give the property back.
    // Leaves the property alone when the application set its own scheme
    // (KColorSchemeManager). Silent: announceScheme() tells Kirigami.
    void syncScheme();
    // Kirigami rereads its colors when the scheme changed since the last call.
    void announceScheme();
    // Whether Kirigami currently gets translucent backgrounds from us.
    bool schemeActive() const { return !m_schemePath.isEmpty(); }

    void polishQuickWidget(QQuickWidget *quick, bool translucentWindow);
    void unpolishQuickWidget(QQuickWidget *quick);

    // From the style's application event filter, for a Qt Quick window: its
    // popup overlay appeared (a dynamic property Qt sets), or its native
    // surface was created.
    void windowEvent(QQuickWindow *window, QEvent *event);
    // Popup backgrounds follow a mode or values change.
    void refreshPopups();

private Q_SLOTS:
    void popupColorChanged();

private:
    static bool opaqueSceneShown();
    void watchWindow(QQuickWindow *window);
    void premultiplyClear(QQuickWindow *window);
    void watchOverlay(QQuickItem *overlay);
    void fixPopups(QQuickItem *overlay);
    void hookBackground(QObject *background);
    void fixBackground(QObject *background);

    QString m_schemePath; // the scheme file the property points at, when we set it
    QString m_announced;  // the scheme Kirigami was last told about
    QList<QPointer<QQuickItem>> m_overlays; // popup overlays, and popup windows' content items
};

} // namespace hx
