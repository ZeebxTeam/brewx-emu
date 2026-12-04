import QtQuick
import QtQuick.Controls.Fusion
import QtQuick.Layouts
import brewx

// A new nightly, a download in progress or a failed check.
Rectangle {
    id: banner

    // `{ status, available, busy, error }` from the updater.
    property var info: ({})

    signal install()
    signal dismiss()

    implicitHeight: 44
    color: banner.info.error ? Theme.dangerDim : Theme.accentDim
    border.color: banner.info.error ? Theme.danger : Theme.accent

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 14
        anchors.rightMargin: 8
        spacing: Theme.gap

        BusyIndicator {
            visible: banner.info.busy === true
            running: visible
            Layout.preferredWidth: 22
            Layout.preferredHeight: 22
        }
        Label {
            Layout.fillWidth: true
            elide: Text.ElideRight
            text: banner.info.status || ""
        }
        BarButton {
            text: "Atualizar"
            highlighted: true
            visible: banner.info.available === true && banner.info.busy !== true
            onClicked: banner.install()
        }
        BarButton {
            text: "Agora não"
            visible: banner.info.busy !== true
            onClicked: banner.dismiss()
        }
    }
}
