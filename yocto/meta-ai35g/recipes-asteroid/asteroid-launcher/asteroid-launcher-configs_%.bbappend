FILESEXTRAPATHS:prepend:ai35g := "${THISDIR}/asteroid-launcher-configs:"
SRC_URI:append:ai35g = " file://ai35g-eglfs-kms.json"

do_install:append:ai35g() {
    install -d ${D}${sysconfdir}
    install -m 0644 ${UNPACKDIR}/ai35g-eglfs-kms.json ${D}${sysconfdir}/ai35g-eglfs-kms.json
}
