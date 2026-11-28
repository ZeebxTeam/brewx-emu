#include "app_icon.h"

#include <QtGui/QGuiApplication>
#include <QtGui/QIcon>

void brewxSetWindowIcon()
{
    // PNGs at every size the shells ask for: an SVG would need the QtSvg image plugin, which
    // the bundles do not ship.
    QIcon icon;
    for (int size : {16, 24, 32, 48, 64, 128, 256})
        icon.addFile(QStringLiteral(":/qt/qml/brewx/icons/brewx-%1.png").arg(size), QSize(size, size));
    QGuiApplication::setWindowIcon(icon);
}
