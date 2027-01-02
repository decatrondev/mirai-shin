{{brand}} {{version}} for Windows — test package

BEFORE YOU OPEN IT
Extract the whole zip to a folder you will not move (right-click,
"Extract All"). If you open it inside the zip, files are missing and it will
not work.

GETTING STARTED
1. Open miraishin-app.exe.
2. The first time, a welcome appears: use "{{t welcome.start}}". Later, if the
   service is off, use "{{t daemon.start}}". Your wallpapers stay on when you
   close the window.
3. In every section, the "{{t guide.open}}" button explains how to use it.

IF WINDOWS SAYS IT PROTECTED YOUR PC
This test package has no digital signature, so Windows warns you. If you got it
from the people who make {{brand}}, choose "More info" and "Run anyway".

IF SOMETHING IS MISSING
- WebView2: a free Microsoft component that draws the window. Windows 11
  includes it. If it is missing, the app tells you and takes you to
  https://developer.microsoft.com/microsoft-edge/webview2/
- The icon next to the clock: Windows may keep it under the “^” arrow. Drag it
  to the taskbar to always see it.
- A file in this folder (the service, a .dll or ffmpeg.exe): extract the whole
  zip again. If it goes missing again, check whether your antivirus removed it.

TO REMOVE IT
1. In Settings, turn off "{{t settings.autostart}}".
2. Close the window. Right-click the {{brand}} icon next to the clock and
   choose “Quit”. If you removed it, open PowerShell in this folder and type:
   .\miraishin-ctl.exe shutdown
3. Delete this folder.
Your wallpapers and settings stay in %APPDATA%\{{appId}}
in case you come back. If you do not want them, delete that folder too.

LICENSE AND SOURCE CODE
{{brand}} is free software under the AGPL-3.0, with an exception for Steam.
Source code of this version: {{source}}
The licenses folder has those licenses and the ones for everything in here.
VERSIONES.txt has the version of each video component. The .dll files are
separate: you can replace them with another compatible build.
