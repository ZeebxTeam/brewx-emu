import QtQuick
import QtQuick.Controls.Fusion
import QtQuick.Layouts
import brewx

// The games under the ROM folder, with a search that ignores case and accents.
Rectangle {
    id: panel

    // `[{ title, path, icon }]`, as `Inspector.scan` returns it.
    property var games: []
    // The package open now, highlighted in the list.
    property string current: ""
    // The ROM folder as the user sees it (already a local path).
    property string folder: ""

    signal gameChosen(string path)
    signal chooseFolder()
    signal rescan()
    // The search gives the keyboard back (Esc, or Enter on a result).
    signal done()

    function focusSearch() {
        search.forceActiveFocus()
        search.selectAll()
    }

    function fold(s) {
        return s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase()
    }

    readonly property string query: fold(search.text.trim())
    readonly property var shown: query.length === 0
                                 ? games
                                 : games.filter(g => fold(g.title).includes(query))

    color: Theme.panel

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 10
        spacing: Theme.gap

        RowLayout {
            Layout.fillWidth: true
            Label {
                text: "Biblioteca"
                font.bold: true
                font.pointSize: 11
            }
            Item { Layout.fillWidth: true }
            Label {
                visible: panel.games.length > 0
                color: Theme.muted
                font.pointSize: 8
                text: panel.query.length > 0
                      ? panel.shown.length + " de " + panel.games.length
                      : panel.games.length + (panel.games.length === 1 ? " jogo" : " jogos")
            }
        }

        TextField {
            id: search
            Layout.fillWidth: true
            visible: panel.games.length > 0
            placeholderText: "Buscar  (Ctrl+F)"
            Keys.onEscapePressed: {
                text = ""
                panel.done()
            }
            onAccepted: {
                if (panel.shown.length > 0)
                    panel.gameChosen(panel.shown[0].path)
            }
        }

        ListView {
            id: list
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: 2
            model: panel.shown
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}

            delegate: ItemDelegate {
                id: row
                required property var modelData
                readonly property bool active: panel.current === modelData.path

                width: ListView.view.width
                height: 48
                focusPolicy: Qt.NoFocus
                hoverEnabled: true
                ToolTip.visible: hovered && title.truncated
                ToolTip.delay: 600
                ToolTip.text: modelData.title

                background: Rectangle {
                    radius: Theme.radius
                    color: row.active ? Theme.accentDim
                         : row.down ? Theme.panel3
                         : row.hovered ? Theme.panel2 : "transparent"
                    Rectangle {
                        visible: row.active
                        width: 3
                        height: parent.height - 16
                        radius: 1.5
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        color: Theme.accent
                    }
                }

                contentItem: RowLayout {
                    spacing: 10
                    Rectangle {
                        Layout.preferredWidth: 36
                        Layout.preferredHeight: 36
                        radius: Theme.radius
                        color: Theme.panel3
                        clip: true
                        Image {
                            id: icon
                            anchors.centerIn: parent
                            width: 32
                            height: 32
                            source: row.modelData.icon
                            fillMode: Image.PreserveAspectFit
                            // Handset icons are pixel art.
                            smooth: false
                            asynchronous: true
                        }
                        // No icon: the title's initial.
                        Label {
                            anchors.centerIn: parent
                            visible: icon.status !== Image.Ready
                            text: row.modelData.title.charAt(0).toUpperCase()
                            color: Theme.accentLight
                            font.bold: true
                            font.pointSize: 12
                        }
                    }
                    Label {
                        id: title
                        Layout.fillWidth: true
                        text: row.modelData.title
                        elide: Text.ElideRight
                        color: row.active ? Theme.accentLight : Theme.text
                        font.bold: row.active
                    }
                }

                onClicked: panel.gameChosen(modelData.path)
            }

            // The three ways the list can be empty, each with its way out.
            ColumnLayout {
                anchors.centerIn: parent
                width: parent.width - 24
                visible: list.count === 0
                spacing: Theme.gap

                Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    font.bold: true
                    text: panel.folder.length === 0 ? "Nenhuma pasta de ROMs"
                        : panel.games.length === 0 ? "Nenhum jogo nesta pasta"
                        : "Nada encontrado"
                }
                Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    color: Theme.muted
                    font.pointSize: 8
                    text: panel.folder.length === 0
                          ? "Escolha a pasta onde ficam seus jogos BREW (.mod, .mif ou .zip)."
                          : panel.games.length === 0
                            ? "Nenhum .mod foi encontrado em " + panel.folder + "."
                            : "Nenhum título contém “" + search.text.trim() + "”."
                }
                BarButton {
                    Layout.alignment: Qt.AlignHCenter
                    visible: panel.games.length === 0
                    highlighted: panel.folder.length === 0
                    outlined: true
                    text: panel.folder.length === 0 ? "Escolher pasta…" : "Escolher outra pasta…"
                    onClicked: panel.chooseFolder()
                }
            }
        }

        // Where the list comes from.
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: 1
            color: Theme.line
            visible: panel.folder.length > 0
        }
        RowLayout {
            Layout.fillWidth: true
            visible: panel.folder.length > 0
            spacing: 4
            Label {
                Layout.fillWidth: true
                text: panel.folder
                elide: Text.ElideMiddle
                color: Theme.faint
                font.pointSize: 8
                ToolTip.visible: folderHover.hovered && truncated
                ToolTip.text: panel.folder
                HoverHandler { id: folderHover }
            }
            BarButton {
                text: "Recarregar"
                font.pointSize: 8
                tip: "Procura de novo os jogos da pasta"
                onClicked: panel.rescan()
            }
            BarButton {
                text: "Trocar"
                font.pointSize: 8
                tip: "Escolhe outra pasta de ROMs"
                onClicked: panel.chooseFolder()
            }
        }
    }
}
