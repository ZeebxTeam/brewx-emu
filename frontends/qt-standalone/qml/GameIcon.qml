import QtQuick
import QtQuick.Controls.Fusion
import brewx

// A game's `.mif` icon in a square tile. Handset icons are tiny pixel art: they grow by whole
// steps without smoothing, so every pixel stays a square block; one larger than the tile shrinks
// to fit. Without an icon, the title's initial.
Rectangle {
    id: tile

    property string source: ""
    property string title: ""
    // The side of the area the icon may use, inside the tile's padding.
    property int box: 64

    implicitWidth: box + 12
    implicitHeight: box + 12
    radius: Theme.radius + 2
    color: Theme.panel3

    Image {
        id: image
        anchors.centerIn: parent
        source: tile.source
        smooth: false
        asynchronous: true
        readonly property real fit: implicitWidth > 0
                                    ? Math.min(tile.box / implicitWidth, tile.box / implicitHeight)
                                    : 1
        readonly property real step: fit >= 1 ? Math.floor(fit) : fit
        width: implicitWidth * step
        height: implicitHeight * step
    }

    Label {
        anchors.centerIn: parent
        visible: image.status !== Image.Ready
        text: tile.title.charAt(0).toUpperCase()
        color: Theme.accentLight
        font.bold: true
        font.pixelSize: Math.max(12, tile.box * 0.45)
    }
}
