#pragma once

#include <QPalette>

namespace hx {

class Config;

// Application palette from the current mode's colors.
//
// Alpha policy (why the roles are not all translucent):
// - Window = Base tier tint and Base = Regular tier tint carry the glass alpha.
//   Qt paints the root of a translucent top-level with palette Window in
//   CompositionMode_Source, so the window ends up with exactly that alpha.
// - Children that autofill with the Window role would compound it; the style
//   turns that autofill off (style.cpp, polishChild).
// - Every role a widget may use as an opaque brush (Button, ToolTipBase, the
//   bevel roles) is opaque.
// The style takes this palette back when an application replaces it (KDE apps
// set KColorScheme's after the style exists), see HyprnuxStyle::reclaimPalette.
// With glass off for this application (option or exception) Window and Base
// are the flattened opaque tiers, since the buffer has no alpha.
QPalette buildPalette(const Config &config);

} // namespace hx
