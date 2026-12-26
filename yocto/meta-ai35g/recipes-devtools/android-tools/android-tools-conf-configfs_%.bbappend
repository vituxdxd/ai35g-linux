FILESEXTRAPATHS:prepend:ai35g := "${THISDIR}/files:"
SRC_URI:append:ai35g = " file://99-ai35g-no-configfs.conf"

do_install:append:ai35g() {
    install -d ${D}${systemd_unitdir}/system/android-tools-adbd.service.d
    install -m 0644 ${UNPACKDIR}/99-ai35g-no-configfs.conf ${D}${systemd_unitdir}/system/android-tools-adbd.service.d/99-ai35g-no-configfs.conf
}

FILES:${PN}:append:ai35g = " ${systemd_unitdir}/system/android-tools-adbd.service.d/99-ai35g-no-configfs.conf"
