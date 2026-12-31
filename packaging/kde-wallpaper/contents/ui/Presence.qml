// Le avisa al servicio cuando este fondo aparece en una pantalla y cuando se va: así sabe si
// alguien puso otro desde Plasma, sin preguntar a cada rato. Pide Plasma 6.2.
import QtQuick
import org.kde.plasma.workspace.dbus as DBus

Item {
    property string screenName

    Component.onDestruction: send(false)

    function send(there) {
        if (screenName === "")
            return;
        DBus.SessionBus.asyncCall({
            service: "net.decatron.MiraiShin",
            path: "/Windows",
            iface: "net.decatron.MiraiShin.Windows",
            member: "Report",
            arguments: [new DBus.string(JSON.stringify({ screen: screenName, there: there }))],
            signature: "(s)"
        });
    }
}
