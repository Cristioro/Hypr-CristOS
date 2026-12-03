import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import "components"

Item {
    id: root
    required property var theme
    required property var core
    property bool active: false
    property bool available: true
    property bool loaded: false
    property var sinks: []
    property var routes: []
    readonly property int defaultOutputIndex: routes.findIndex(route => route.active)
    property int expandedStream: -1
    readonly property string helper: Quickshell.env("HOME") + "/.config/quickshell/cristos-cc/audio-mixer.py"

    function refresh() {
        if (active && !snapshotProc.running)
            snapshotProc.running = true;
    }
    function applySnapshot(data) {
        if (!data.ok) {
            available = false;
            loaded = true;
            return;
        }
        available = true;
        loaded = true;
        sinks = data.sinks || [];
        const newRoutes = data.routes || [];
        if (JSON.stringify(routes) !== JSON.stringify(newRoutes))
            routes = newRoutes;
        const incoming = data.streams || [];
        // Actualizar por ID sin destruir el delegado mientras se arrastra.
        for (let i = streams.count - 1; i >= 0; --i) {
            if (!incoming.some(s => s.streamId === streams.get(i).streamId))
                streams.remove(i);
        }
        for (let i = 0; i < incoming.length; ++i) {
            const s = incoming[i];
            let current = -1;
            for (let j = 0; j < streams.count; ++j)
                if (streams.get(j).streamId === s.streamId) { current = j; break; }
            if (current === -1) {
                streams.insert(i, s);
            } else {
                if (current !== i) streams.move(current, i, 1);
                for (const key of Object.keys(s))
                    streams.setProperty(i, key, s[key]);
            }
        }
        if (!incoming.some(s => s.streamId === expandedStream))
            expandedStream = -1;
    }
    function act(action, target, value) {
        const cmd = ["python3", helper, action, String(target)];
        if (value !== undefined) cmd.push(String(value));
        Quickshell.execDetached(cmd);
        refreshTimer.restart();
    }

    ListModel { id: streams }
    Process {
        id: snapshotProc
        command: ["python3", root.helper]
        stdout: StdioCollector {
            onStreamFinished: {
                try { root.applySnapshot(JSON.parse(this.text)); }
                catch (e) { root.available = false; root.loaded = true; }
            }
        }
        onExited: (code, status) => {
            if (code !== 0) { root.available = false; root.loaded = true; }
        }
    }
    Timer {
        interval: 2000
        running: root.active
        repeat: true
        onTriggered: root.refresh()
    }
    Timer {
        id: refreshTimer
        interval: 400
        onTriggered: root.refresh()
    }
    onActiveChanged: {
        if (active) refresh();
        else expandedStream = -1;
    }

    Flickable {
        anchors.fill: parent
        clip: true
        contentWidth: width
        contentHeight: content.implicitHeight
        boundsBehavior: Flickable.StopAtBounds
        ColumnLayout {
            id: content
            width: parent.width
            spacing: 10

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: masterLayout.implicitHeight + 28
                radius: 16
                color: Qt.rgba(root.theme.surface.r, root.theme.surface.g, root.theme.surface.b, 0.75)
                ColumnLayout {
                    id: masterLayout
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 4
                    RowLayout {
                        Layout.fillWidth: true
                        Text { text: root.core.muted ? "󰖁" : "󰕾"; color: root.theme.primary; font.family: root.theme.fontFamily; font.pixelSize: 18 }
                        Text { text: "Volumen general"; color: root.theme.foreground; font.family: "Noto Sans"; font.pixelSize: 13; font.bold: true; Layout.fillWidth: true }
                        Text { text: root.core.muted ? "Silenciado" : root.core.volume + "%"; color: root.theme.foregroundMuted; font.family: "Noto Sans"; font.pixelSize: 12 }
                        Rectangle {
                            implicitWidth: 30; implicitHeight: 26; radius: 9
                            color: masterMute.containsMouse ? root.theme.surfaceHigh : "transparent"
                            Text { anchors.centerIn: parent; text: root.core.muted ? "󰖁" : "󰕾"; color: root.theme.foregroundMuted; font.family: root.theme.fontFamily; font.pixelSize: 16 }
                            MouseArea { id: masterMute; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: root.core.toggleMute() }
                        }
                    }
                    GlassSlider { theme: root.theme; value: root.core.volume; onReleased: v => root.core.setVolume(v) }
                    Text {
                        text: "Salida general"
                        color: root.theme.foregroundMuted
                        font.family: "Noto Sans"
                        font.pixelSize: 11
                    }
                    Controls.ComboBox {
                        id: outputSelector
                        Layout.fillWidth: true
                        enabled: root.available && root.routes.length > 0
                        model: root.routes
                        textRole: "description"
                        currentIndex: root.defaultOutputIndex
                        displayText: currentIndex < 0 ? "Sin salida predeterminada" : currentText
                        Accessible.name: "Salida de audio predeterminada"
                        font.family: "Noto Sans"
                        font.pixelSize: 12
                        contentItem: Text {
                            text: outputSelector.displayText
                            color: root.theme.foreground
                            font: outputSelector.font
                            leftPadding: 10
                            rightPadding: 30
                            elide: Text.ElideRight
                            verticalAlignment: Text.AlignVCenter
                        }
                        background: Rectangle {
                            implicitHeight: 32
                            radius: 9
                            color: outputSelector.hovered ? root.theme.surfaceHigh : "transparent"
                            border.color: outputSelector.activeFocus ? root.theme.primary : root.theme.foregroundMuted
                        }
                        onActivated: index => {
                            const route = root.routes[index];
                            if (route && !route.active)
                                root.act("default", route.name, route.port || undefined);
                            currentIndex = Qt.binding(() => root.defaultOutputIndex);
                        }
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.topMargin: 4
                Text { text: "Aplicaciones"; color: root.theme.foreground; font.family: "Noto Sans"; font.pixelSize: 13; font.bold: true; Layout.fillWidth: true }
                Text { text: root.available ? streams.count + (streams.count === 1 ? " flujo" : " flujos") : "Sin conexión"; color: root.theme.foregroundMuted; font.family: "Noto Sans"; font.pixelSize: 11 }
            }
            Text {
                visible: !root.loaded || !root.available || streams.count === 0
                Layout.fillWidth: true
                text: !root.loaded ? "Cargando audio…"
                    : !root.available ? "No se pudo conectar al servicio de audio."
                    : "No hay aplicaciones reproduciendo audio."
                color: root.theme.foregroundMuted
                font.family: "Noto Sans"
                font.pixelSize: 12
                wrapMode: Text.WordWrap
                Layout.topMargin: 12
            }
            Repeater {
                model: streams
                delegate: Rectangle {
                    id: card
                    required property int streamId
                    required property string app
                    required property string title
                    required property int volume
                    required property bool muted
                    required property int sinkId
                    required property string sinkName
                    required property bool paused
                    visible: root.available
                    Layout.fillWidth: true
                    implicitHeight: streamLayout.implicitHeight + 24
                    radius: 15
                    color: Qt.rgba(root.theme.surface.r, root.theme.surface.g, root.theme.surface.b, 0.72)
                    ColumnLayout {
                        id: streamLayout
                        anchors.fill: parent
                        anchors.margins: 12
                        spacing: 3
                        RowLayout {
                            Layout.fillWidth: true
                            Text { text: "󰎆"; color: root.theme.primary; font.family: root.theme.fontFamily; font.pixelSize: 18 }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 1
                                Text {
                                    text: card.app + (card.paused ? " · pausado" : "")
                                    color: root.theme.foreground; font.family: "Noto Sans"; font.pixelSize: 12; font.bold: true
                                    elide: Text.ElideRight; Layout.fillWidth: true
                                }
                                Text {
                                    visible: !!card.title
                                    text: card.title
                                    color: root.theme.foregroundMuted; font.family: "Noto Sans"; font.pixelSize: 11
                                    elide: Text.ElideRight; Layout.fillWidth: true
                                }
                            }
                            Text { text: card.muted ? "Silenciado" : card.volume + "%"; color: root.theme.foregroundMuted; font.family: "Noto Sans"; font.pixelSize: 11 }
                            Rectangle {
                                implicitWidth: 30; implicitHeight: 26; radius: 9
                                color: muteHover.containsMouse ? root.theme.surfaceHigh : "transparent"
                                Text { anchors.centerIn: parent; text: card.muted ? "󰖁" : "󰕾"; color: card.muted ? root.theme.error : root.theme.foregroundMuted; font.family: root.theme.fontFamily; font.pixelSize: 16 }
                                MouseArea { id: muteHover; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: root.act("mute", card.streamId) }
                            }
                        }
                        GlassSlider {
                            theme: root.theme
                            value: Math.min(100, card.volume)
                            onReleased: v => root.act("volume", card.streamId, v)
                        }
                        Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: 30
                            radius: 9
                            color: outputHover.containsMouse ? root.theme.surfaceHigh : Qt.rgba(root.theme.foreground.r, root.theme.foreground.g, root.theme.foreground.b, 0.04)
                            RowLayout {
                                anchors.fill: parent; anchors.leftMargin: 8; anchors.rightMargin: 8; spacing: 6
                                Text { text: "󰓃"; color: root.theme.primary; font.family: root.theme.fontFamily; font.pixelSize: 14 }
                                Text { text: card.sinkName; color: root.theme.foregroundMuted; font.family: "Noto Sans"; font.pixelSize: 11; Layout.fillWidth: true; elide: Text.ElideRight }
                                Text { text: root.expandedStream === card.streamId ? "⌃" : "⌄"; color: root.theme.foregroundMuted; font.pixelSize: 13 }
                            }
                            MouseArea {
                                id: outputHover
                                anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                onClicked: root.expandedStream = root.expandedStream === card.streamId ? -1 : card.streamId
                            }
                        }
                        ColumnLayout {
                            visible: root.expandedStream === card.streamId
                            Layout.fillWidth: true
                            spacing: 2
                            Repeater {
                                model: root.sinks
                                delegate: Rectangle {
                                    id: output
                                    required property var modelData
                                    Layout.fillWidth: true
                                    implicitHeight: 30
                                    radius: 8
                                    color: outputMouse.containsMouse ? root.theme.surfaceHigh : "transparent"
                                    RowLayout {
                                        anchors.fill: parent; anchors.leftMargin: 9; anchors.rightMargin: 9
                                        Text { text: output.modelData.index === card.sinkId ? "✓" : " "; color: root.theme.primary; font.pixelSize: 12 }
                                        Text { text: output.modelData.description; color: root.theme.foreground; font.family: "Noto Sans"; font.pixelSize: 11; elide: Text.ElideRight; Layout.fillWidth: true }
                                    }
                                    MouseArea {
                                        id: outputMouse
                                        anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                        onClicked: {
                                            if (output.modelData.index !== card.sinkId)
                                                root.act("move", card.streamId, output.modelData.index);
                                            root.expandedStream = -1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
