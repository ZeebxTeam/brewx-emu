import QtQuick
import QtQuick.Controls.Fusion
import brewx

// A short fact about the open game: its BREW version, its screen, its state.
Rectangle {
    id: chip

    property alias text: label.text
    property color dot: "transparent"

    implicitWidth: row.implicitWidth + 16
    implicitHeight: 22
    radius: height / 2
    color: Theme.panel2
    border.color: Theme.line

    Row {
        id: row
        anchors.centerIn: parent
        spacing: 6
        Rectangle {
            visible: chip.dot.a > 0
            anchors.verticalCenter: parent.verticalCenter
            width: 7
            height: 7
            radius: 3.5
            color: chip.dot
        }
        Label {
            id: label
            color: Theme.muted
            font.pointSize: 8
        }
    }
}
