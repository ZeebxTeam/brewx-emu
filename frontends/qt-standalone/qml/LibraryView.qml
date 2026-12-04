import QtQuick
import QtQuick.Controls.Fusion
import QtQuick.Layouts
import brewx

// The library screen: the games under the ROM folder, as a grid or a list, with a search that
// ignores case and accents. Choosing one hands the window over to the game.
Rectangle {
    id: library

    // `[{ title, path, icon }]`, as `Inspector.scan` returns it.
    property var games: []
    // The ROM folder as the user sees it (a local path), empty before one is chosen.
    property string folder: ""
    // 0 grid, 1 list.
    property int viewMode: 0
    // Why the last game did not open; empty when nothing went wrong.
    property string message: ""
    property var updateState: ({})
    property bool updateDismissed: false
    property bool canUpdate: false

    signal play(string path)
    signal details(string path, string title)
    signal chooseFolder()
    signal openFile()
    signal openGameFolder()
    signal rescan()
    signal viewModeChosen(int mode)
    signal dismissMessage()
    signal install()
    signal dismissUpdate()
    signal checkUpdates()

    function fold(s) {
        return s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase()
    }

    readonly property string query: fold(search.text.trim())
    readonly property var shown: query.length === 0
                                 ? games
                                 : games.filter(g => fold(g.title).includes(query))
    readonly property var view: viewMode === 1 ? list : grid

    function focusSearch() {
        search.forceActiveFocus()
        search.selectAll()
    }

    function focusView() {
        view.forceActiveFocus()
    }

    function playIndex(index) {
        if (index >= 0 && index < shown.length)
            play(shown[index].path)
    }

    function openMenu(index, item) {
        gameMenu.index = index
        // The mouse opens it where it clicked; the Menu key, over the chosen game.
        if (item)
            gameMenu.popup(item, item.width / 2, item.height / 2)
        else
            gameMenu.popup()
    }

    color: Theme.bg

    // One menu for both views, opened over the card or row.
    Menu {
        id: gameMenu
        property int index: -1
        onClosed: library.focusView()
        MenuItem {
            text: "Jogar"
            onTriggered: library.playIndex(gameMenu.index)
        }
        MenuItem {
            text: "Detalhes e ajustes…"
            onTriggered: {
                const g = library.shown[gameMenu.index]
                if (g)
                    library.details(g.path, g.title)
            }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        UpdateBanner {
            Layout.fillWidth: true
            visible: !library.updateDismissed
                     && (library.updateState.busy || library.updateState.available
                         || library.updateState.error)
            info: library.updateState
            onInstall: library.install()
            onDismiss: library.dismissUpdate()
        }

        // The toolbar.
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: Theme.barHeight + 4
            color: Theme.panel

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 14
                anchors.rightMargin: 12
                spacing: Theme.gap

                Image {
                    source: "../icons/brewx-64.png"
                    Layout.preferredWidth: 28
                    Layout.preferredHeight: 28
                    mipmap: true
                }
                Label {
                    Layout.rightMargin: 14
                    textFormat: Text.StyledText
                    text: "brew<font color='" + Theme.accent + "'>x</font>"
                    font.bold: true
                    font.pointSize: 15
                }
                BarButton {
                    id: openButton
                    text: "Abrir  ▾"
                    highlighted: true
                    tip: "Abre um jogo fora da biblioteca"
                    onClicked: openMenu.open()

                    Menu {
                        id: openMenu
                        y: openButton.height + 4
                        MenuItem { text: "Arquivo…  (Ctrl+O)"; onTriggered: library.openFile() }
                        MenuItem { text: "Pasta de um jogo…"; onTriggered: library.openGameFolder() }
                    }
                }
                BarButton {
                    text: "Pasta de ROMs"
                    tip: library.folder.length > 0 ? library.folder : "Escolhe onde ficam seus jogos"
                    onClicked: library.chooseFolder()
                }
                BarButton {
                    text: "Recarregar"
                    enabled: library.folder.length > 0
                    tip: "Procura de novo os jogos da pasta"
                    onClicked: library.rescan()
                }

                Item { Layout.fillWidth: true }

                // Not checkable: clicking would flip `checked` and break its binding to the mode.
                Row {
                    spacing: 2
                    BarButton {
                        text: "Grade"
                        checked: library.viewMode === 0
                        onClicked: library.viewModeChosen(0)
                    }
                    BarButton {
                        text: "Lista"
                        checked: library.viewMode === 1
                        onClicked: library.viewModeChosen(1)
                    }
                }

                TextField {
                    id: search
                    Layout.preferredWidth: 240
                    Layout.leftMargin: 6
                    placeholderText: "Buscar  (Ctrl+F)"
                    rightPadding: clear.visible ? 28 : 8
                    onTextChanged: {
                        grid.currentIndex = 0
                        list.currentIndex = 0
                    }
                    // Esc clears and gives the arrows back to the games; Enter plays the chosen
                    // one, the first result until someone moves.
                    Keys.onEscapePressed: {
                        text = ""
                        library.focusView()
                    }
                    Keys.onReturnPressed: library.playIndex(library.view.currentIndex)
                    Keys.onEnterPressed: library.playIndex(library.view.currentIndex)
                    Keys.onDownPressed: library.focusView()

                    BarButton {
                        id: clear
                        anchors.right: parent.right
                        anchors.rightMargin: 2
                        anchors.verticalCenter: parent.verticalCenter
                        visible: search.text.length > 0
                        text: "×"
                        leftPadding: 6
                        rightPadding: 6
                        topPadding: 0
                        bottomPadding: 0
                        onClicked: {
                            search.text = ""
                            library.focusView()
                        }
                    }
                }
            }

            Rectangle {
                anchors.bottom: parent.bottom
                width: parent.width
                height: 1
                color: Theme.line
            }
        }

        // Why the last game did not open.
        Rectangle {
            Layout.fillWidth: true
            Layout.margins: 12
            Layout.bottomMargin: 0
            Layout.preferredHeight: messageRow.implicitHeight + 16
            visible: library.message.length > 0
            radius: Theme.radius
            color: Theme.dangerDim
            border.color: Theme.danger

            RowLayout {
                id: messageRow
                anchors.fill: parent
                anchors.margins: 8
                anchors.leftMargin: 12
                Label {
                    Layout.fillWidth: true
                    wrapMode: Text.WrapAnywhere
                    text: library.message
                }
                BarButton {
                    text: "×"
                    tip: "Fechar"
                    onClicked: library.dismissMessage()
                }
            }
        }

        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true

            LibraryGrid {
                id: grid
                anchors.fill: parent
                anchors.leftMargin: 8
                anchors.rightMargin: 8
                visible: library.viewMode === 0
                games: library.shown
                onOpen: (index) => library.playIndex(index)
                onMenu: (index, item) => library.openMenu(index, item)
            }

            LibraryList {
                id: list
                anchors.fill: parent
                visible: library.viewMode === 1
                games: library.shown
                folder: library.folder
                onOpen: (index) => library.playIndex(index)
                onMenu: (index, item) => library.openMenu(index, item)
            }

            // The three ways the library can be empty, each with its way out.
            ColumnLayout {
                anchors.centerIn: parent
                width: Math.min(parent.width - 48, 440)
                visible: library.shown.length === 0
                spacing: 10

                Image {
                    Layout.alignment: Qt.AlignHCenter
                    Layout.preferredWidth: 104
                    Layout.preferredHeight: 104
                    Layout.bottomMargin: 6
                    visible: library.games.length === 0
                    source: "../icons/brewx-256.png"
                    mipmap: true
                }
                Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    font.pointSize: 14
                    font.bold: true
                    text: library.folder.length === 0 ? "Bem-vindo ao brewx"
                        : library.games.length === 0 ? "Nenhum jogo nesta pasta"
                        : "Nada encontrado"
                }
                Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    color: Theme.muted
                    text: library.folder.length === 0
                          ? "Escolha a pasta onde ficam seus jogos BREW (.mod, .mif ou .zip), "
                            + "ou arraste um jogo para esta janela."
                          : library.games.length === 0
                            ? "Nenhum .mod foi encontrado em " + library.folder + "."
                            : "Nenhum título contém “" + search.text.trim() + "”."
                }
                RowLayout {
                    Layout.alignment: Qt.AlignHCenter
                    Layout.topMargin: 6
                    visible: library.games.length === 0
                    spacing: Theme.gap
                    BarButton {
                        highlighted: true
                        text: library.folder.length === 0 ? "Escolher pasta de ROMs…"
                                                          : "Escolher outra pasta…"
                        onClicked: library.chooseFolder()
                    }
                    BarButton {
                        outlined: true
                        text: "Abrir arquivo…"
                        onClicked: library.openFile()
                    }
                }
            }
        }

        // The status bar.
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: 28
            color: Theme.panel

            Rectangle { width: parent.width; height: 1; color: Theme.line }

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 6
                spacing: Theme.gap

                Label {
                    visible: library.games.length > 0
                    font.pointSize: 8
                    color: Theme.muted
                    text: library.query.length > 0
                          ? library.shown.length + " de " + library.games.length + " jogos"
                          : library.games.length + (library.games.length === 1 ? " jogo" : " jogos")
                }
                Label {
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    font.pointSize: 8
                    color: Theme.faint
                    text: "Setas escolhem, Enter joga  ·  botão direito: detalhes e ajustes"
                }
                Label {
                    visible: (library.updateState.build || "").length > 0
                    color: Theme.faint
                    font.pointSize: 8
                    text: "build " + library.updateState.build
                }
                BarButton {
                    text: "Verificar atualizações"
                    visible: library.canUpdate
                    font.pointSize: 8
                    topPadding: 2
                    bottomPadding: 2
                    onClicked: library.checkUpdates()
                }
            }
        }
    }
}
