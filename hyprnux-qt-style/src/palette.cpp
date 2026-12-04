#include "palette.h"

#include "config.h"
#include "paint.h"

namespace hx {

namespace {

QColor opaque(QColor c)
{
    c.setAlpha(255);
    return c;
}

} // namespace

QPalette buildPalette(const Config &config)
{
    const ModeColors &c = config.colors();
    const bool glass = config.glassActive();
    const bool dark = config.isDark();

    const QColor window = config.surface(Tier::Base, glass);
    const QColor base = config.surface(Tier::Regular, glass);
    // Opaque stand-in for the window, for roles that must not be see-through.
    const QColor flatWindow = config.surface(Tier::Base, false);
    const QColor button = opaque(paint::over(c.hover, flatWindow));
    // The accent fills behind text; as text on a dark surface it is too dark,
    // so links use the focus color, which is tuned for contrast on the surface.
    const QColor link = opaque(c.borderFocus);

    QPalette p;
    auto set = [&p](QPalette::ColorGroup g, QPalette::ColorRole r, const QColor &color) { p.setColor(g, r, color); };
    auto all = [&p](QPalette::ColorRole r, const QColor &color) { p.setColor(r, color); };

    all(QPalette::Window, window);
    all(QPalette::WindowText, c.textPrimary);
    all(QPalette::Base, base);
    // Painted over the Base fill: a hover-level tint gives the zebra rows.
    all(QPalette::AlternateBase, c.hover);
    all(QPalette::Text, c.textPrimary);
    all(QPalette::Button, button);
    all(QPalette::ButtonText, c.textPrimary);
    all(QPalette::BrightText, dark ? QColor(Qt::white) : QColor(Qt::black));
    // Text selection is accent at 30%; item views paint their own pill from accentContainer.
    all(QPalette::Highlight, paint::withAlpha(c.accent, 0x4D));
    all(QPalette::HighlightedText, c.textPrimary);
    all(QPalette::Link, link);
    all(QPalette::LinkVisited, opaque(c.textSecondary));
    all(QPalette::PlaceholderText, c.textDisabled);
    all(QPalette::ToolTipBase, c.surfacePopup);
    all(QPalette::ToolTipText, c.textTertiary);
#if QT_VERSION >= QT_VERSION_CHECK(6, 6, 0)
    all(QPalette::Accent, opaque(c.accent));
#endif

    // Bevel roles some styles still read (Breeze derives separators from them).
    all(QPalette::Light, opaque(paint::over(c.hover, flatWindow)));
    all(QPalette::Midlight, opaque(paint::over(c.borderSubtle, flatWindow)));
    all(QPalette::Mid, opaque(paint::over(c.borderEmphasis, flatWindow)));
    all(QPalette::Dark, opaque(paint::over(c.pressed, flatWindow)));
    all(QPalette::Shadow, QColor(0, 0, 0));

    // Disabled: text_disabled for text, fills at half strength.
    set(QPalette::Disabled, QPalette::WindowText, c.textDisabled);
    set(QPalette::Disabled, QPalette::Text, c.textDisabled);
    set(QPalette::Disabled, QPalette::ButtonText, c.textDisabled);
    set(QPalette::Disabled, QPalette::HighlightedText, c.textDisabled);
    set(QPalette::Disabled, QPalette::PlaceholderText, c.textDisabled);
    set(QPalette::Disabled, QPalette::Highlight, c.hover);
    set(QPalette::Disabled, QPalette::Base, paint::disabled(base));
    set(QPalette::Disabled, QPalette::Button, paint::disabled(button));

    return p;
}

} // namespace hx
