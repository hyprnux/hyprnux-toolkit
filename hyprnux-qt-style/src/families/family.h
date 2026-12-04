// Interface every control-family module implements. A family answers only for
// the elements it owns and returns false / std::nullopt for everything else, in
// which case the next family is asked and finally Breeze (the base style).
//
// Rules:
// - One element is owned by exactly one family (see each header). The first
//   family to answer wins, in the order of registry.cpp.
// - To adjust Breeze's answer instead of replacing it, call
//   `style.baseStyle()->...` (Breeze nests through our proxy already).
// - Colors, radii and tiers come from the style (`style.colors()`,
//   `style.radius()`, `style.surface()`), never from literals.
// - A family only edits its own two files (family.h/.cpp pair); helpers shared
//   by several families go through paint.h.
#pragma once

#include <QRect>
#include <QSize>
#include <QStyle>

#include <optional>
#include <vector>

class QPainter;
class QStyleHintReturn;
class QStyleOption;
class QStyleOptionComplex;
class QWidget;

namespace hx {

class HyprnuxStyle;

class Family {
public:
    virtual ~Family() = default;
    virtual const char *name() const = 0;

    virtual bool drawPrimitive(const HyprnuxStyle &, QStyle::PrimitiveElement, const QStyleOption *, QPainter *,
                               const QWidget *) const
    {
        return false;
    }
    virtual bool drawControl(const HyprnuxStyle &, QStyle::ControlElement, const QStyleOption *, QPainter *,
                             const QWidget *) const
    {
        return false;
    }
    virtual bool drawComplexControl(const HyprnuxStyle &, QStyle::ComplexControl, const QStyleOptionComplex *,
                                    QPainter *, const QWidget *) const
    {
        return false;
    }
    virtual std::optional<int> pixelMetric(const HyprnuxStyle &, QStyle::PixelMetric, const QStyleOption *,
                                           const QWidget *) const
    {
        return std::nullopt;
    }
    virtual std::optional<QSize> sizeFromContents(const HyprnuxStyle &, QStyle::ContentsType, const QStyleOption *,
                                                  const QSize & /*contents*/, const QWidget *) const
    {
        return std::nullopt;
    }
    virtual std::optional<QRect> subElementRect(const HyprnuxStyle &, QStyle::SubElement, const QStyleOption *,
                                                const QWidget *) const
    {
        return std::nullopt;
    }
    virtual std::optional<QRect> subControlRect(const HyprnuxStyle &, QStyle::ComplexControl,
                                                const QStyleOptionComplex *, QStyle::SubControl,
                                                const QWidget *) const
    {
        return std::nullopt;
    }
    virtual std::optional<QStyle::SubControl> hitTestComplexControl(const HyprnuxStyle &, QStyle::ComplexControl,
                                                                    const QStyleOptionComplex *, const QPoint &,
                                                                    const QWidget *) const
    {
        return std::nullopt;
    }
    virtual std::optional<int> styleHint(const HyprnuxStyle &, QStyle::StyleHint, const QStyleOption *,
                                         const QWidget *, QStyleHintReturn *) const
    {
        return std::nullopt;
    }

    // Per-widget setup that belongs to the family (attributes, properties).
    // Must be idempotent: the style re-runs unpolish+polish on a live config
    // reload. Breeze has already polished the widget when this runs.
    virtual void polish(const HyprnuxStyle &, QWidget *) const {}
    virtual void unpolish(const HyprnuxStyle &, QWidget *) const {}
};

// Family order = ask order. Defined in registry.cpp.
const std::vector<const Family *> &families();

} // namespace hx
