import QtQuick
import QtQuick.Controls.Fusion
import QtQuick.Layouts
import brewx

// What brewx decided about the package and why: the settings that override the detection,
// the detection report and the runtime journal.
Rectangle {
    id: panel

    property alias versionModel: versionBox.model
    property alias resolutionModel: resolutionBox.model
    property alias versionIndex: versionBox.currentIndex
    property alias resolutionIndex: resolutionBox.currentIndex
    property alias logFilter: filter.text

    property string report: ""
    property bool hasPackage: false
    property bool running: false
    property bool logging: false
    property string logPath: ""
    property string logMessage: ""

    signal settingsChanged()
    signal restartRequested()
    signal logToggled()
    // A selector gives the keyboard back to the game.
    signal done()

    color: Theme.panel

    component SectionTitle: Label {
        color: Theme.faint
        font.pointSize: 8
        font.bold: true
        font.capitalization: Font.AllUppercase
        font.letterSpacing: 1
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 12
        spacing: 10

        SectionTitle { text: "Configuração" }

        GridLayout {
            Layout.fillWidth: true
            columns: 2
            columnSpacing: 10
            rowSpacing: 6
            Label { text: "Versão BREW"; color: Theme.muted }
            ComboBox {
                id: versionBox
                Layout.fillWidth: true
                focusPolicy: Qt.NoFocus
                onActivated: { panel.settingsChanged(); panel.done() }
            }
            Label { text: "Resolução"; color: Theme.muted }
            ComboBox {
                id: resolutionBox
                Layout.fillWidth: true
                focusPolicy: Qt.NoFocus
                onActivated: { panel.settingsChanged(); panel.done() }
            }
        }
        Label {
            Layout.fillWidth: true
            wrapMode: Text.WordWrap
            color: Theme.faint
            font.pointSize: 8
            text: "“Automático” usa a detecção abaixo. Force um valor se o jogo abrir "
                  + "com a tela ou a versão erradas."
        }
        BarButton {
            Layout.fillWidth: true
            visible: panel.hasPackage
            outlined: true
            text: "Reiniciar com estes ajustes"
            shortcut: "Ctrl+R"
            tip: "Abre o jogo de novo com a versão e a resolução escolhidas"
            onClicked: panel.restartRequested()
        }

        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: Theme.line }

        SectionTitle { text: "Detecção" }

        ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            TextArea {
                readOnly: true
                selectByMouse: true
                // The report's columns line up only unwrapped; the hint without a package is prose.
                wrapMode: panel.hasPackage ? TextEdit.NoWrap : TextEdit.Wrap
                text: panel.report
                color: Theme.text
                font.family: Theme.mono
                font.pointSize: 8
                background: Rectangle {
                    radius: Theme.radius
                    color: Theme.bg
                    border.color: Theme.line
                }
            }
        }

        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: Theme.line }

        SectionTitle { text: "Log de execução" }

        RowLayout {
            Layout.fillWidth: true
            spacing: 6
            TextField {
                id: filter
                Layout.fillWidth: true
                enabled: !panel.logging
                font.pointSize: 8
                placeholderText: "Filtro de chamadas (vazio = todas)"
                onAccepted: panel.done()
            }
            BarButton {
                text: panel.logging ? "Parar" : "Gravar"
                highlighted: !panel.logging && panel.running
                enabled: panel.running || panel.logging
                shortcut: "Ctrl+L"
                tip: "Grava as mensagens do jogo e as chamadas de API em um arquivo"
                onClicked: panel.logToggled()
            }
        }
        Label {
            Layout.fillWidth: true
            visible: text.length > 0
            wrapMode: Text.WrapAnywhere
            color: panel.logging ? Theme.accentLight : Theme.muted
            font.pointSize: 8
            text: panel.logMessage
        }
    }
}
