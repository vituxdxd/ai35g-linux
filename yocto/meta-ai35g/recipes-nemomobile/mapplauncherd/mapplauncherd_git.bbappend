# ai35g installs its Rust single-instance helper from ai35g-daemons (/usr/bin/single-instance).
# Remove the upstream binary from mapplauncherd so the path belongs to ai35g-daemons.
do_install:append:ai35g() {
    rm -f ${D}${bindir}/single-instance
}
