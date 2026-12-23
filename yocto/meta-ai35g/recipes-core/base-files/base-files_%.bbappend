FILESEXTRAPATHS:prepend:ai35g := "${THISDIR}/${PN}:"
COMPATIBLE_MACHINE:ai35g = "ai35g"
SRC_URI += "file://machine-info"
do_install:append:ai35g() {
    install -m 0644 ${UNPACKDIR}/machine-info ${D}${sysconfdir}/machine-info
}
