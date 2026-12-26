FILESEXTRAPATHS:prepend:ai35g := "${THISDIR}/pulseaudio:"

RDEPENDS:pulseaudio-server:remove:ai35g = "pulseaudio-modules-droid-jb2q"
RDEPENDS:pulseaudio-server:append:ai35g = " pulseaudio-module-alsa-card pulseaudio-module-alsa-sink pulseaudio-module-alsa-source pulseaudio-module-udev-detect alsa-utils"
