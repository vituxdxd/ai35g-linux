FILESEXTRAPATHS:prepend := "${THISDIR}/ngfd:"
SRC_URI:append:ai35g = " file://ngfd.ini"
do_install:append:ai35g() {
    install -m 0644 ${UNPACKDIR}/ngfd.ini ${D}/usr/share/ngfd/ngfd.ini
}
