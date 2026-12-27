# 3D mouse (SpaceMouse)

> **New, and not yet tried on a real device by us.** It was written from public descriptions of what these mice send
> and tested with made-up reports. If a direction feels wrong, or yours isn't found, please
> [open an issue](https://github.com/jackharvest/shapecraft/issues/new/choose) and name the model.

Plug in a 3Dconnexion SpaceMouse (or pair it) and it moves the view: nothing to turn on, and it can be plugged in or
pulled out at any time. The model follows your hand:

| The puck | The model |
| --- | --- |
| Push left or right, lift or press down | Moves left, right, up or down |
| Push away, pull towards you | Moves away (smaller), comes closer (bigger) |
| Twist, tilt | Turns about the middle of the view |
| Left button | Zoom to fit: the selection, or everything |
| Right button | Opens the View popover with the standard views; again closes it |

On the bigger models (SpaceMouse Pro, Enterprise, SpacePilot Pro) the **Fit** key fits and **Menu** opens the views.
On a Universal Receiver ShapeCraft can't tell which model is paired, so there the first button fits and the second
opens the views. Other keys do nothing yet.

It works while a tool runs and while the mouse drags a handle. It waits while a window such as Preferences is open, on a
drawing's sheet, on the home screen, and whenever another app is in front. A straight-on view (a sketch, Top) stays flat
while you pan and zoom, until you clearly turn the puck.

**Preferences ▸ Input ▸ SpaceMouse** shows whether one is connected and has its speed, a switch for each kind of movement
that goes the wrong way for you, and **Keep the horizon level**. Turn that off to lean the view sideways too.

## macOS and Windows

3Dconnexion's own software isn't needed. On Windows both can usually share the device; if the view moves twice or
scrolls oddly, turn off what it does for ShapeCraft in 3Dconnexion's settings.

On macOS, 3Dconnexion's driver (`3DxWare` / `3DconnexionHelper`) often opens the SpaceMouse exclusively, which prevents
direct HID access even when Input Monitoring is allowed. If Preferences says **In use by another app**, quit
`3DconnexionHelper` (or stop 3DxWare) and ShapeCraft will connect within a few seconds.

If Preferences says **Can't be read** on a Mac, allow ShapeCraft in **System Settings ▸ Privacy & Security ▸ Input
Monitoring** and restart ShapeCraft. After updating ShapeCraft to a new version, remove the old entry with **−**, add
ShapeCraft back with **+**, and restart it so macOS grants permission to the updated app.

## Linux

If [spacenavd](https://spacenav.sourceforge.net/) runs, ShapeCraft uses it, with the speed and buttons set there.

Without it ShapeCraft reads the device itself, which Linux allows only with a small udev rule. The .deb, .rpm and AUR
packages bring it: after installing, plug the SpaceMouse in again. For the AppImage or a build of your own, save
[70-shapecraft-spacemouse.rules](../packaging/linux/70-shapecraft-spacemouse.rules) and add it once:

```sh
sudo cp 70-shapecraft-spacemouse.rules /etc/udev/rules.d/
sudo udevadm control --reload
```

Then plug the SpaceMouse in again. The snap can't reach the device or spacenavd, because snaps are sealed off from both.
