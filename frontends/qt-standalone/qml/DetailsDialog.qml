import QtQuick
import QtQuick.Controls.Fusion
import QtQuick.Layouts
import brewx

// A game's details from the library, before playing: what was detected and the settings to
// force. Whatever is declared inside is the panel.
Popup {
    id: dialog

    default property alias panel: slot.data
    property string path: ""
    property string title: ""

    signal play(string path)

    modal: true
    dim: true
    anchors.centerIn: Overlay.overlay
    width: Math.min(620, Overlay.overlay ? Overlay.overlay.width - 40 : 620)
    height: Math.min(560, Overlay.overlay ? Overlay.overlay.height - 40 : 560)
    padding: 0

    background: Rectangle {
        radius: 10
        color: Theme.panel
        border.color: Theme.line
    }

    contentItem: ColumnLayout {
        spacing: 0

        RowLayout {
            Layout.fillWidth: true
            Layout.margins: 14
            Layout.bottomMargin: 4
            Label {
                Layout.fillWidth: true
                text: dialog.title
                elide: Text.ElideRight
                font.bold: true
                font.pointSize: 13
            }
        }
        Label {
            Layout.fillWidth: true
            Layout.leftMargin: 14
            Layout.rightMargin: 14
            text: dialog.path
            elide: Text.ElideMiddle
            color: Theme.faint
            font.pointSize: 8
        }

        Item {
            id: slot
            Layout.fillWidth: true
            Layout.fillHeight: true
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.margins: 12
            Layout.topMargin: 0
            spacing: Theme.gap
            Item { Layout.fillWidth: true }
            BarButton {
                text: "Fechar"
                outlined: true
                onClicked: dialog.close()
            }
            BarButton {
                text: "Jogar"
                highlighted: true
                onClicked: {
                    dialog.close()
                    dialog.play(dialog.path)
                }
            }
        }
    }
}
