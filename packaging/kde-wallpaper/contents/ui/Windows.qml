// Ventanas encima del fondo de esta pantalla (fase 3.3), con la lista de ventanas de
// Plasma (org.kde.taskmanager). Solo cuenta las de esta pantalla, del escritorio virtual y
// de la actividad que se ven, y no las minimizadas. Va en su propio archivo y se carga con un
// Loader: si Plasma no deja usar la lista, el fondo sigue igual (sin pausa por ventanas).
// Probado en el 3.0: avisa 0,2–0,4 s después de cada cambio, igual que KWin.
import QtQuick
import org.kde.taskmanager as TaskManager

Item {
    id: tasks

    property rect screenGeometry
    // Hay alguna ventana en pantalla completa / maximizada encima del fondo.
    property bool fullScreen: false
    property bool maximized: false
    // Ahí está la ventana en uso / una sola tapa casi toda la pantalla (fase 4.11). El tamaño se
    // lee solo si hace falta: Plasma lo avisa en cada paso al arrastrar una ventana.
    property bool active: false
    property bool needSize: false
    property bool covering: false
    // Las apps que se ven aquí, [app, está al frente], para Rules.qml. Solo si hacen falta.
    property bool needApps: false
    property var apps: []

    onNeedSizeChanged: Qt.callLater(refresh)
    onNeedAppsChanged: Qt.callLater(refresh)

    TaskManager.VirtualDesktopInfo { id: desktops }
    TaskManager.ActivityInfo { id: activities }

    TaskManager.TasksModel {
        id: windows
        groupMode: TaskManager.TasksModel.GroupDisabled
        filterByScreen: true
        filterByVirtualDesktop: true
        filterByActivity: true
        screenGeometry: tasks.screenGeometry
        virtualDesktop: desktops.currentDesktop
        activity: activities.currentActivity
    }

    Repeater {
        id: rows
        model: windows
        delegate: Item {
            readonly property bool fullScreen: model.IsFullScreen === true
            readonly property bool maximized: model.IsMaximized === true
            readonly property bool minimized: model.IsMinimized === true
            readonly property bool active: model.IsActive === true
            readonly property string app: tasks.needApps && model.IsWindow === true ? String(model.AppId || "") : ""
            // Cuánto tapa, en tres pasos: al arrastrar cambia el tamaño o el lugar en cada cuadro, y
            // así solo se avisa al cruzar un límite. Un Timer aquí haría redibujar la pantalla.
            readonly property int cover: tasks.needSize ? tasks.steps(model.Geometry) : 0
            onActiveChanged: Qt.callLater(tasks.refresh)
            onAppChanged: Qt.callLater(tasks.refresh)
            onCoverChanged: Qt.callLater(tasks.refresh)
            onFullScreenChanged: Qt.callLater(tasks.refresh)
            onMaximizedChanged: Qt.callLater(tasks.refresh)
            onMinimizedChanged: Qt.callLater(tasks.refresh)
        }
        onItemAdded: Qt.callLater(tasks.refresh)
        onItemRemoved: Qt.callLater(tasks.refresh)
    }

    // Cuánto de la pantalla tapa una ventana: 2 desde el 90 %, 1 desde el 85 %, 0 menos.
    function steps(r) {
        if (!r)
            return 0;
        const s = tasks.screenGeometry;
        const w = Math.min(r.x + r.width, s.x + s.width) - Math.max(r.x, s.x);
        const h = Math.min(r.y + r.height, s.y + s.height) - Math.max(r.y, s.y);
        const part = w > 0 && h > 0 && s.width > 0 && s.height > 0 ? w * h / (s.width * s.height) : 0;
        return part >= 0.9 ? 2 : part >= 0.85 ? 1 : 0;
    }

    // Se llama con Qt.callLater: junta los cambios seguidos y corre cuando la lista ya cambió.
    function refresh() {
        let full = false, max = false, active = false, most = 0;
        const apps = [];
        for (let i = 0; i < rows.count; i++) {
            const w = rows.itemAt(i);
            if (!w || w.minimized)
                continue;
            if (w.fullScreen)
                full = true;
            if (w.maximized)
                max = true;
            if (w.active)
                active = true;
            if (w.app !== "")
                apps.push([w.app, w.active]);
            most = Math.max(most, w.cover);
        }
        tasks.fullScreen = full;
        tasks.maximized = max;
        tasks.active = active;
        // Desde el 90 % y hasta bajar del 85 %, igual que `pause::covers_most` en el servicio.
        tasks.covering = most >= (tasks.covering ? 1 : 2);
        if (JSON.stringify(apps) !== JSON.stringify(tasks.apps))
            tasks.apps = apps;
    }

    Component.onCompleted: refresh()
}
