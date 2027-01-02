// Le avisa al servicio cuando este fondo aparece en una pantalla y cuando se va: así sabe si
// alguien puso otro desde Plasma, sin preguntar a cada rato. También cada vez que el video se pausa
// por una ventana o sigue, para saber cuánto duró (fase 4.14). Pide Plasma 6.2.
import QtQuick
import org.kde.plasma.workspace.dbus as DBus

Item {
    property string screenName
    // Por qué ventana está en pausa, o vacío.
    property string covered
    // Lo cambia el servicio al arrancar: hay que avisarle todo de nuevo. Vacío: no le hace falta.
    property string token
    // Plasma puede tener más de uno para la misma pantalla.
    readonly property string instance: Math.random().toString(36).slice(2)

    onCoveredChanged: tell()
    onScreenNameChanged: tell()
    onTokenChanged: tell()
    Component.onDestruction: send(false)

    function tell() {
        if (token !== "")
            call({ screen: screenName, id: instance, covered: covered });
    }

    function send(there) {
        call({ screen: screenName, id: instance, covered: covered, there: there });
    }

    function call(what) {
        if (screenName === "")
            return;
        DBus.SessionBus.asyncCall({
            service: "net.decatron.MiraiShin",
            path: "/Windows",
            iface: "net.decatron.MiraiShin.Windows",
            member: "Report",
            arguments: [new DBus.string(JSON.stringify(what))],
            signature: "(s)"
        });
    }
}
