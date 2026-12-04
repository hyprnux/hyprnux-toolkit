// The build without Qt Quick (the Qt 5 style, CMakeLists.txt): QuickGlass does
// nothing, so the style keeps one code path. Kirigami keeps its own colors and
// Qt Quick content stays opaque.
#include "quick.h"

namespace hx {

QuickGlass::QuickGlass(QObject *parent)
    : QObject(parent)
{
}

QuickGlass::~QuickGlass() = default;

void QuickGlass::syncScheme() {}

void QuickGlass::announceScheme() {}

void QuickGlass::polishQuickWidget(QQuickWidget *, bool) {}

void QuickGlass::unpolishQuickWidget(QQuickWidget *) {}

void QuickGlass::windowEvent(QQuickWindow *, QEvent *) {}

void QuickGlass::refreshPopups() {}

// Declared as a slot in quick.h, so moc refers to it.
void QuickGlass::popupColorChanged() {}

} // namespace hx
