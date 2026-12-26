FILESEXTRAPATHS:prepend:ai35g := "${THISDIR}/usb-moded:"

SRC_URI:append:ai35g = " \
    file://usb-moded.service \
    file://init_gfs \
    file://init_gfs.service \
    file://ai35g-defaults.ini \
    file://dyn-modes/adb_mode.ini \
    file://run/adb-startserver.ini \
    file://adbd-prepare.service \
    file://10-ai35g-android-tools.preset \
    file://0001-Wait-for-FunctionFS-FFS_ACTIVE-before-configfs_set_u.patch \
"

do_install:append:ai35g() {
    install -d ${D}/usr/bin ${D}${systemd_unitdir}/system/sysinit.target.wants ${D}${systemd_unitdir}/system-preset
    install -m 0755 ${UNPACKDIR}/init_gfs ${D}/usr/bin/init_gfs
    install -m 0644 ${UNPACKDIR}/init_gfs.service ${D}${systemd_unitdir}/system/init_gfs.service
    ln -sf ../init_gfs.service ${D}${systemd_unitdir}/system/sysinit.target.wants/init_gfs.service

    install -m 0644 ${UNPACKDIR}/adbd-prepare.service ${D}${systemd_unitdir}/system/adbd-prepare.service
    install -m 0644 ${UNPACKDIR}/10-ai35g-android-tools.preset ${D}${systemd_unitdir}/system-preset/10-ai35g-android-tools.preset

    install -m 0644 ${UNPACKDIR}/ai35g-defaults.ini ${D}/etc/usb-moded/ai35g-defaults.ini
    rm -f ${D}/etc/usb-moded/usb-moded.ini
    install -m 0644 ${UNPACKDIR}/dyn-modes/adb_mode.ini ${D}/etc/usb-moded/dyn-modes/adb_mode.ini
    install -m 0644 ${UNPACKDIR}/run/adb-startserver.ini ${D}/etc/usb-moded/run/adb-startserver.ini
}

FILES:${PN}:append:ai35g = " \
    /usr/bin/init_gfs \
    ${systemd_unitdir}/system/init_gfs.service \
    ${systemd_unitdir}/system/sysinit.target.wants/init_gfs.service \
    ${systemd_unitdir}/system/adbd-prepare.service \
    ${systemd_unitdir}/system-preset/10-ai35g-android-tools.preset \
    /etc/usb-moded/ai35g-defaults.ini \
"
