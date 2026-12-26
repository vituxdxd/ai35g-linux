FILESEXTRAPATHS:prepend:ai35g := "${THISDIR}/${PN}:"
SRC_URI:append:ai35g = " file://99-ai35g-hw.rules"
do_install:append:ai35g() {
    install -d ${D}${sysconfdir}/udev/rules.d
    install -m 0644 ${UNPACKDIR}/99-ai35g-hw.rules ${D}${sysconfdir}/udev/rules.d/99-ai35g-hw.rules
}
