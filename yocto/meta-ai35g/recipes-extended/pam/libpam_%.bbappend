# The T820 AFBC workaround must also reach Qt apps/boosters, not only the
# compositor (which gets it from 10-platform.conf).
do_install:append:ai35g() {
    echo "PAN_MESA_DEBUG=noafbc" >> ${D}${sysconfdir}/environment
}
