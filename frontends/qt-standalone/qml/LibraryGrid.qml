import QtQuick
import QtQuick.Controls.Fusion
import brewx

// The library as a grid of cards: the icon large, the title below. As many columns as fit, the
// leftover width split on both sides so the grid sits in the middle.
GridView {
    id: grid

    // `[{ title, path, icon }]`, already filtered by the search.
    property var games: []

    // A card was chosen to play: click, Enter or Space.
    signal open(int index)
    // Right click (`item` null: at the pointer) or the Menu key (over `item`).
    signal menu(int index, Item item)

    readonly property int cardWidth: 136
    readonly property int cardHeight: 156

    model: games
    clip: true
    focus: true
    cellWidth: cardWidth + 10
    cellHeight: cardHeight + 10
    leftMargin: Math.max(0, (width - Math.max(1, Math.floor(width / cellWidth)) * cellWidth) / 2)
    topMargin: 12
    bottomMargin: 12
    keyNavigationWraps: false
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar {}

    Keys.onReturnPressed: if (count > 0) open(currentIndex)
    Keys.onEnterPressed: if (count > 0) open(currentIndex)
    Keys.onSpacePressed: if (count > 0) open(currentIndex)
    Keys.onMenuPressed: if (currentItem) menu(currentIndex, currentItem)

    delegate: Item {
        id: card

        required property int index
        required property var modelData
        readonly property bool chosen: GridView.isCurrentItem && grid.activeFocus

        width: grid.cellWidth
        height: grid.cellHeight

        Rectangle {
            anchors.centerIn: parent
            width: grid.cardWidth
            height: grid.cardHeight
            radius: 10
            color: touch.containsMouse ? Theme.panel2 : Theme.panel
            border.width: card.chosen ? 2 : 1
            border.color: card.chosen ? Theme.accent : Theme.line

            GameIcon {
                id: icon
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.top: parent.top
                anchors.topMargin: 12
                box: 80
                source: card.modelData.icon
                title: card.modelData.title
            }

            Label {
                anchors.top: icon.bottom
                anchors.topMargin: 8
                anchors.horizontalCenter: parent.horizontalCenter
                width: parent.width - 16
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
                text: card.modelData.title
                color: card.chosen ? Theme.accentLight : Theme.text
            }

            MouseArea {
                id: touch
                anchors.fill: parent
                hoverEnabled: true
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                // The click gives the keyboard back to the grid: coming from the search, the
                // arrows stayed in the field.
                onClicked: (mouse) => {
                    grid.forceActiveFocus()
                    grid.currentIndex = card.index
                    if (mouse.button === Qt.RightButton)
                        grid.menu(card.index, null)
                    else
                        grid.open(card.index)
                }
            }

            ToolTip.visible: touch.containsMouse
            ToolTip.delay: 600
            ToolTip.text: card.modelData.title
        }
    }
}
