#include "style.h"

#include <QStyleFactory>
#include <QStylePlugin>

namespace {

// Breeze, else Fusion. Never our own key: an override such as
// QT_STYLE_OVERRIDE=hyprnux (or a null base, which QProxyStyle resolves to
// the application style) would make the style wrap itself.
QStyle *createBaseStyle()
{
    static bool building = false;
    if (building)
        return nullptr;
    building = true;
    QStyle *base = QStyleFactory::create(QStringLiteral("Breeze"));
    if (qobject_cast<hx::HyprnuxStyle *>(base)) {
        delete base;
        base = nullptr;
    }
    if (!base)
        base = QStyleFactory::create(QStringLiteral("Fusion"));
    building = false;
    return base;
}

} // namespace

class HyprnuxStylePlugin : public QStylePlugin {
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QStyleFactoryInterface_iid FILE "hyprnux.json")
public:
    QStyle *create(const QString &key) override
    {
        if (key.compare(QLatin1String("hyprnux"), Qt::CaseInsensitive) != 0)
            return nullptr;
        QStyle *base = createBaseStyle();
        return base ? new hx::HyprnuxStyle(base) : nullptr;
    }
};

#include "plugin.moc"
