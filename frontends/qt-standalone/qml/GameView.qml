import QtQuick
import QtQuick.Controls.Fusion
import QtQuick.Layouts
import brewx

// The game screen: the whole window is the game's, with a slim bar on top for what is done with
// it. In full screen the bar hides, and comes back while the pointer is at the top edge.
// Whatever is declared inside goes in the side panel (the details), shown with `showSide`.
Rectangle {
    id: view

    default property alias side: sideSlot.data
    property alias screen: gameScreen

    property string icon: ""
    property bool paused: false
    property bool fullScreen: false
    property bool showSide: false

    signal back()
    signal restart()
    signal togglePause()
    signal toggleFullScreen()
    signal toggleSide()
    signal showKeys()

    readonly property bool hasGame: gameScreen.game.length > 0
    readonly property bool barShown: !fullScreen || topHover.reveal

    function takeFocus() {
        gameScreen.forceActiveFocus()
    }

    color: "black"

    // The pointer near the top edge, in full screen: the bar slides over the game.
    HoverHandler {
        id: topHover
        readonly property bool reveal: hovered && point.position.y < Theme.barHeight + 8
    }

    // The bar.
    Rectangle {
        id: bar
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        height: Theme.barHeight
        z: 2
        visible: view.barShown
        color: Theme.panel

        Rectangle {
            anchors.bottom: parent.bottom
            width: parent.width
            height: 1
            color: Theme.line
        }

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 8
            anchors.rightMargin: 8
            spacing: Theme.gap

            BarButton {
                text: "←  Biblioteca"
                shortcut: "Ctrl+W"
                tip: "Fecha o jogo e volta para a lista"
                onClicked: view.back()
            }
            Rectangle { Layout.preferredWidth: 1; Layout.preferredHeight: 24; color: Theme.line }

            GameIcon {
                Layout.leftMargin: 4
                box: 24
                implicitWidth: 28
                implicitHeight: 28
                visible: view.hasGame
                source: view.icon
                title: gameScreen.game
            }
            Label {
                Layout.maximumWidth: 280
                visible: view.hasGame
                text: gameScreen.game
                elide: Text.ElideRight
                font.bold: true
            }
            Chip { visible: view.hasGame; text: "BREW " + gameScreen.brew }
            Chip { visible: view.hasGame; text: gameScreen.resolution }
            Chip {
                visible: view.hasGame
                text: !gameScreen.running ? "Parado" : view.paused ? "Pausado" : "Rodando"
                dot: !gameScreen.running ? Theme.danger : view.paused ? Theme.accentLight : Theme.ok
            }
            Chip {
                visible: gameScreen.logging
                text: "Gravando log"
                dot: Theme.danger
            }

            Item { Layout.fillWidth: true }

            BarButton {
                text: view.paused ? "Continuar" : "Pausar"
                enabled: gameScreen.running
                shortcut: "Ctrl+P"
                tip: view.paused ? "Continua o jogo" : "Congela o jogo"
                onClicked: view.togglePause()
            }
            BarButton {
                text: "Reiniciar"
                shortcut: "Ctrl+R"
                tip: "Abre o jogo de novo"
                onClicked: view.restart()
            }
            BarButton {
                text: "Teclas"
                shortcut: "Ctrl+K"
                tip: "Como o teclado vira o teclado do aparelho"
                onClicked: view.showKeys()
            }
            BarButton {
                text: "Detalhes"
                checked: view.showSide
                shortcut: "Ctrl+I"
                tip: "Configuração, detecção e log"
                onClicked: view.toggleSide()
            }
            BarButton {
                text: view.fullScreen ? "Sair da tela cheia" : "Tela cheia"
                shortcut: "F11"
                onClicked: view.toggleFullScreen()
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        // In full screen the bar floats over the game instead of taking its room.
        anchors.topMargin: view.fullScreen ? 0 : bar.height
        spacing: 0

        // The stage.
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true

            GameScreen {
                id: gameScreen
                anchors.fill: parent
                anchors.margins: view.fullScreen ? 0 : 12
                focus: true
                Keys.onPressed: (event) => {
                    if (!event.isAutoRepeat && gameScreen.keyEvent(event.key, true))
                        event.accepted = true
                }
                Keys.onReleased: (event) => {
                    if (!event.isAutoRepeat && gameScreen.keyEvent(event.key, false))
                        event.accepted = true
                }
                TapHandler { onTapped: view.takeFocus() }
            }

            // Paused: the frame stays, dimmed.
            Rectangle {
                anchors.fill: parent
                visible: view.paused && gameScreen.running
                color: "#b0000000"
                ColumnLayout {
                    anchors.centerIn: parent
                    spacing: 6
                    Label {
                        Layout.alignment: Qt.AlignHCenter
                        text: "Pausado"
                        font.pointSize: 20
                        font.bold: true
                    }
                    Label {
                        Layout.alignment: Qt.AlignHCenter
                        text: "Clique ou Ctrl+P para continuar"
                        color: Theme.muted
                    }
                }
                TapHandler { onTapped: view.togglePause() }
            }

            // The game stopped, or (on a restart) did not open: its last frame, if any, stays
            // visible above this.
            Rectangle {
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 24
                width: Math.min(parent.width - 48, 560)
                height: stopped.implicitHeight + 24
                visible: !gameScreen.running && gameScreen.problem.length > 0
                radius: 10
                color: Theme.dangerDim
                border.color: Theme.danger

                RowLayout {
                    id: stopped
                    anchors.fill: parent
                    anchors.margins: 12
                    spacing: 12
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Label {
                            text: view.hasGame ? "O jogo parou" : "Não foi possível abrir o jogo"
                            font.bold: true
                        }
                        Label {
                            Layout.fillWidth: true
                            wrapMode: Text.WrapAnywhere
                            maximumLineCount: 3
                            elide: Text.ElideRight
                            text: gameScreen.problem
                            color: Theme.muted
                            font.pointSize: 8
                        }
                    }
                    BarButton {
                        text: "Biblioteca"
                        outlined: true
                        onClicked: view.back()
                    }
                    BarButton {
                        text: "Reiniciar"
                        highlighted: true
                        onClicked: view.restart()
                    }
                }
            }
        }

        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: 1
            color: Theme.line
            visible: sideSlot.visible
        }
        Item {
            id: sideSlot
            Layout.preferredWidth: 330
            Layout.fillHeight: true
            visible: view.showSide && !view.fullScreen
        }
    }
}
