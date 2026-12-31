// Qué apps están abiertas, para las reglas por app del servicio (fase 4.11). Se carga solo si
// hay una regla o alguien está eligiendo una app. Pide Plasma 6.2 (org.kde.plasma.workspace.dbus).
// Se lo manda al servicio por D-Bus y no lo escribe en ningún lado. Los títulos no se leen.
import QtQuick
import org.kde.taskmanager as TaskManager
import org.kde.plasma.workspace.dbus as DBus

Item {
    id: rules

    property string screenName
    // Las que se ven en esta pantalla: [app, está al frente] (las mira Windows.qml).
    property var here: []
    // Lo cambia el servicio cada vez que empieza a mirar: hay que mandarle todo de nuevo.
    property string token
    property string last: ""

    onTokenChanged: { last = ""; soon.start(); }
    onHereChanged: soon.start()
    onScreenNameChanged: soon.start()
    // Pusieron otro fondo en esta pantalla: lo que se dijo de ella ya no vale.
    Component.onDestruction: report(JSON.stringify({ token: token, screen: screenName, bye: true }))

    // Junta los cambios seguidos.
    Timer { id: soon; interval: 200; onTriggered: rules.send() }

    // Todas: también las minimizadas y las de otros monitores, escritorios y actividades.
    TaskManager.TasksModel {
        id: windows
        groupMode: TaskManager.TasksModel.GroupDisabled
        filterByScreen: false
        filterByVirtualDesktop: false
        filterByActivity: false
    }

    Repeater {
        id: rows
        model: windows
        delegate: Item {
            readonly property bool isWindow: model.IsWindow === true
            readonly property string app: String(model.AppId || "")
            readonly property string name: String(model.AppName || "")
            readonly property bool front: model.IsActive === true
            onAppChanged: soon.start()
            onNameChanged: soon.start()
            onFrontChanged: soon.start()
        }
        onItemAdded: soon.start()
        onItemRemoved: soon.start()
    }

    function send() {
        const open = [];
        for (let i = 0; i < rows.count; i++) {
            const w = rows.itemAt(i);
            if (w && w.isWindow && w.app !== "")
                open.push([w.app, w.name, w.front]);
        }
        const text = JSON.stringify({ token: token, screen: screenName, open: open, here: here });
        if (text === last)
            return;
        last = text;
        report(text);
    }

    function report(text) {
        DBus.SessionBus.asyncCall({
            service: "net.decatron.MiraiShin",
            path: "/Windows",
            iface: "net.decatron.MiraiShin.Windows",
            member: "Report",
            arguments: [new DBus.string(text)],
            signature: "(s)"
        });
    }
}
