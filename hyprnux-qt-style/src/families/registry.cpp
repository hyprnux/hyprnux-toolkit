// Ask order of the families. `focus` first so nothing else draws a focus
// rectangle; `surfaces` last since it owns the generic frames other families
// paint their own way first.
#include "buttons.h"
#include "checks.h"
#include "focus.h"
#include "inputs.h"
#include "itemviews.h"
#include "menus.h"
#include "scrollbars.h"
#include "sliders.h"
#include "surfaces.h"
#include "tabs.h"

#include <vector>

namespace hx {

const std::vector<const Family *> &families()
{
    static const std::vector<const Family *> list{
        &focusFamily(),
        &buttonsFamily(),
        &checksFamily(),
        &inputsFamily(),
        &slidersFamily(),
        &scrollbarsFamily(),
        &tabsFamily(),
        &menusFamily(),
        &itemviewsFamily(),
        &surfacesFamily()};
    return list;
}

} // namespace hx
