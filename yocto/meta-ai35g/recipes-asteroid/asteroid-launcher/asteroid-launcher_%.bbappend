FILESEXTRAPATHS:prepend := "${THISDIR}/files:"
SRC_URI += " \
    file://0001-watchface-clamp-chargecolor-index.patch \
    file://0002-ai35g-enable-drm-ambient-mode.patch \
    file://0003-launcher-double-tap-clock-sleep.patch \
    file://0004-launcher-android-recents-switcher.patch \
    file://0005-ai35g-raise-existing-window-on-shortcut.patch \
    file://0006-ai35g-fix-gesture-return-and-shortcuts.patch \
    file://0007-ai35g-native-recents-and-gesture-lifecycle.patch \
    file://000-flatmesh.qml \
    file://10-libinput-only.conf \
    file://20-wants-booster.conf \
"

# ai35g runs mainline eglfs_kms + libinput, which already opens /dev/input/event2
# (hyn_ts), event3 (power key), and event4 (crown). The upstream -plugin evdevtouch
# opens event2 a second time, duplicating touch events and breaking swipe-back.
# Also pull booster-asteroid-qt6 back up whenever asteroid-launcher restarts.
do_install:append:ai35g() {
    install -d ${D}${sysconfdir}/systemd/user/asteroid-launcher.service.d
    install -m 0644 ${UNPACKDIR}/10-libinput-only.conf \
        ${D}${sysconfdir}/systemd/user/asteroid-launcher.service.d/10-libinput-only.conf
    install -m 0644 ${UNPACKDIR}/20-wants-booster.conf \
        ${D}${sysconfdir}/systemd/user/asteroid-launcher.service.d/20-wants-booster.conf
    install -m 0644 ${UNPACKDIR}/000-flatmesh.qml \
        ${D}${datadir}/asteroid-launcher/wallpapers/full/000-flatmesh.qml
}

FILES:${PN}:append:ai35g = " \
    ${sysconfdir}/systemd/user/asteroid-launcher.service.d/10-libinput-only.conf \
    ${sysconfdir}/systemd/user/asteroid-launcher.service.d/20-wants-booster.conf \
    ${datadir}/asteroid-launcher/wallpapers/full/000-flatmesh.qml \
"
