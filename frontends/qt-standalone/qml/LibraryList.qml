import QtQuick
import QtQuick.Controls.Fusion
import QtQuick.Layouts
import brewx

// The library as a list: one game per row, the icon small and, beside the title, where the
// package is under the ROM folder — what tells two releases of the same game apart.
ListView {
    id: list

    // `[{ title, path, icon }]`, already filtered by the search.
    property var games: []
    // The ROM folder, cut from the start of each path.
    property string folder: ""

    signal open(int index)
    signal menu(int index, Item item)

    function relative(path) {
        const p = path.replace(/\\/g, "/")
        const f = folder.replace(/\\/g, "/").replace(/\/$/, "")
        return f.length > 0 && p.startsWith(f + "/") ? p.substring(f.length + 1) : p
    }

    model: games
    clip: true
    focus: true
    spacing: 2
    topMargin: 8
    bottomMargin: 8
    // Margins, not the delegate's `x`: the view places its delegates and overrides that.
    leftMargin: 12
    rightMargin: 12
    keyNavigationWraps: false
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar {}

    Keys.onReturnPressed: if (count > 0) open(currentIndex)
    Keys.onEnterPressed: if (count > 0) open(currentIndex)
    Keys.onSpacePressed: if (count > 0) open(currentIndex)
    Keys.onMenuPressed: if (currentItem) menu(currentIndex, currentItem)

    delegate: Rectangle {
        id: row

        required property int index
        required property var modelData
        readonly property bool chosen: ListView.isCurrentItem && list.activeFocus

        width: ListView.view.width - list.leftMargin - list.rightMargin
        height: 60
        radius: Theme.radius
        color: chosen ? Theme.accentDim : touch.containsMouse ? Theme.panel2 : "transparent"
        border.width: chosen ? 1 : 0
        border.color: Theme.accent

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 8
            anchors.rightMargin: 12
            spacing: 12

            GameIcon {
                box: 36
                source: row.modelData.icon
                title: row.modelData.title
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                Label {
                    Layout.fillWidth: true
                    text: row.modelData.title
                    elide: Text.ElideRight
                    font.bold: true
                    color: row.chosen ? Theme.accentLight : Theme.text
                }
                Label {
                    Layout.fillWidth: true
                    text: list.relative(row.modelData.path)
                    elide: Text.ElideMiddle
                    color: Theme.faint
                    font.pointSize: 8
                }
            }
        }

        MouseArea {
            id: touch
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onClicked: (mouse) => {
                list.forceActiveFocus()
                list.currentIndex = row.index
                if (mouse.button === Qt.RightButton)
                    list.menu(row.index, null)
                else
                    list.open(row.index)
            }
        }
    }
}
