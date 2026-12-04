// HyprnuxStyle: a QProxyStyle over Breeze (Fusion when Breeze is missing).
// Breeze keeps every element the families do not restyle; the families
// (src/families) answer first for the elements they own. The style itself owns
// the palette, the translucent top-levels and the live config reload; Qt Quick
// content is src/quick.h's.
#pragma once

#include "config.h"

#include <QProxyStyle>

namespace hx {

class QuickGlass;

class HyprnuxStyle : public QProxyStyle {
    Q_OBJECT
public:
    // `base` is owned; must not be null and must not itself be a HyprnuxStyle.
    explicit HyprnuxStyle(QStyle *base);
    ~HyprnuxStyle() override;

    // --- values, for the families
    static const ModeColors &colors() { return Config::instance().colors(); }
    static const RaisedButton &raised() { return Config::instance().raised(); }
    static bool secondaryRaised() { return Config::instance().values().secondaryRaised; }
    static bool isDark() { return Config::instance().isDark(); }
    static int radius(Radius r) { return Config::instance().radius(r); }
    static QColor surface(Tier t, bool translucent = true) { return Config::instance().surface(t, translucent); }
    // Whether a widget's top-level has an alpha buffer (surface tints apply
    // as is) or is opaque (use surface(tier, false)).
    static bool isTranslucent(const QWidget *w);

    // --- QStyle
    QPalette standardPalette() const override;
    void polish(QPalette &palette) override;
    void polish(QApplication *app) override;
    void unpolish(QApplication *app) override;
    void polish(QWidget *widget) override;
    void unpolish(QWidget *widget) override;
    using QProxyStyle::polish;
    using QProxyStyle::unpolish;

    void drawPrimitive(PrimitiveElement element, const QStyleOption *option, QPainter *painter,
                       const QWidget *widget) const override;
    void drawControl(ControlElement element, const QStyleOption *option, QPainter *painter,
                     const QWidget *widget) const override;
    void drawComplexControl(ComplexControl control, const QStyleOptionComplex *option, QPainter *painter,
                            const QWidget *widget) const override;
    int pixelMetric(PixelMetric metric, const QStyleOption *option, const QWidget *widget) const override;
    QSize sizeFromContents(ContentsType type, const QStyleOption *option, const QSize &contentsSize,
                           const QWidget *widget) const override;
    QRect subElementRect(SubElement element, const QStyleOption *option, const QWidget *widget) const override;
    QRect subControlRect(ComplexControl control, const QStyleOptionComplex *option, SubControl subControl,
                         const QWidget *widget) const override;
    SubControl hitTestComplexControl(ComplexControl control, const QStyleOptionComplex *option, const QPoint &pos,
                                     const QWidget *widget) const override;
    int styleHint(StyleHint hint, const QStyleOption *option, const QWidget *widget,
                  QStyleHintReturn *returnData) const override;

protected:
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    // Palette and per-widget state after a config or color scheme change.
    void applyLive();
    // Reduce motion: Qt's application-wide UI effects (animated and faded menus,
    // combo, tooltips, toolbox) follow the values; see the definition.
    void applyMotion();
    // Puts our palette back when the application (KDE's KStyleManager, a
    // KColorScheme) replaced it: see the comment at the definition.
    void reclaimPalette();
    // Palette copies inside widgets follow an application palette change.
    void followApplicationPalette(const QPalette &before, const QPalette &now);
    // Our own per-widget setup (translucency, palette override, autofill) and
    // its exact inverse; families' polish/unpolish run alongside.
    void applyToWidget(QWidget *widget);
    void revertWidget(QWidget *widget);
    void makeTranslucent(QWidget *window);
    void dropTranslucent(QWidget *window);
    void polishWindow(QWidget *window);
    void syncWindowPalette(QWidget *window);
    void polishChild(QWidget *widget);
    bool drawWindowBackground(const QStyleOption *option, QPainter *painter, const QWidget *widget) const;

    QPalette makePalette() const;

    QuickGlass *m_quick; // Qt Quick content: Kirigami colors, scene clear colors, popups
    bool m_applying = false;
    bool m_motionReduced = false;    // the UI effects are off because of reduceMotion
    bool m_effectsBefore[6] = {};    // what the application had, while m_motionReduced
    int m_reclaims = 0; // consecutive palette replacements taken back
    // Whether the application palette was last built for a glass app; the name
    // used by `exceptions` is often set after the style exists.
    mutable bool m_paletteGlass = true;
    // The palette last built, for the cheap "is the application's still ours" check.
    mutable QPalette m_palette;
    mutable bool m_paletteValid = false;
};

} // namespace hx
