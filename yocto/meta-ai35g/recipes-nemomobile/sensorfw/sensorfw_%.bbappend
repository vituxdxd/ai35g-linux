FILESEXTRAPATHS:prepend := "${THISDIR}/${PN}:"

SRC_URI:append:ai35g = " \
    file://0001-iioadaptor-fix-magnetometer-axes-and-units.patch \
    file://primaryuse.conf \
"

do_install:append:ai35g() {
    install -d ${D}${sysconfdir}/sensorfw
    install -m 0644 ${UNPACKDIR}/primaryuse.conf ${D}${sysconfdir}/sensorfw/primaryuse.conf
}
